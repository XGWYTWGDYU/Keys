//! 导入：浏览器 / Apple 密码 / Bitwarden 等的 CSV、1Password 的 .1pux。
use crate::{error::*, model::*, vault::Core};
use serde_json::Value;
use std::io::Read;

fn login(title: &str, url: &str, user: &str, pass: &str, otp: &str, notes: &str) -> Item {
    let mut i = Item::default();
    i.kind = "login".into();
    i.title = if title.is_empty() { crate::matching::host(url).unwrap_or_default() } else { title.strip_suffix(&format!(" ({user})")).filter(|t| !user.is_empty() && !t.is_empty()).unwrap_or(title).into() };
    i.urls = url.split(',').map(|u| u.trim().to_string()).filter(|u| !u.is_empty()).collect();
    i.fields = vec![Field::new("username", "用户名", "text", user), Field::new("password", "密码", "secret", pass)];
    if !otp.is_empty() {
        i.fields.push(Field::new("otp", "验证码", "otp", otp));
    }
    i.notes = notes.into();
    i
}

pub fn parse_csv(data: &[u8]) -> Result<Vec<Item>> {
    let data = data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data);
    let bad = |e: csv::Error| Error::new("import", format!("CSV 无法解析：{e}"));
    let mut r = csv::ReaderBuilder::new().flexible(true).from_reader(data);
    let head: Vec<String> = r.headers().map_err(bad)?.iter().map(|h| h.trim().to_lowercase().replace([' ', '-'], "_")).collect();
    let col = |names: &[&str]| head.iter().position(|h| names.contains(&h.as_str()));
    let title = col(&["title", "name", "标题", "名称"]);
    let url = col(&["url", "urls", "website", "login_uri", "web_site", "网址", "网站"]);
    let user = col(&["username", "login_username", "user", "login", "email", "用户名"]);
    let pass = col(&["password", "login_password", "密码"]);
    let otp = col(&["otpauth", "otp", "totp", "login_totp", "one_time_password", "验证码"]);
    let note = col(&["notes", "note", "extra", "comments", "备注"]);
    if pass.is_none() {
        return err("import", "CSV 里找不到密码列，请确认第一行是列名");
    }
    let mut out = vec![];
    for rec in r.records() {
        let rec = rec.map_err(bad)?;
        let g = |c: Option<usize>| c.and_then(|c| rec.get(c)).unwrap_or("").trim().to_string();
        if g(title).is_empty() && g(url).is_empty() && g(pass).is_empty() {
            continue;
        }
        out.push(login(&g(title), &g(url), &g(user), &g(pass), &g(otp), &g(note)));
    }
    Ok(out)
}

/// 按内容识别格式
pub fn parse_any(data: &[u8]) -> Result<Vec<Item>> {
    if data.starts_with(b"PK") { parse_1pux(data) } else { parse_csv(data) }
}

pub fn parse_1pux(data: &[u8]) -> Result<Vec<Item>> {
    let bad = || Error::new("import", "不是有效的 1PUX 文件");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|_| bad())?;
    let mut raw = String::new();
    z.by_name("export.data").map_err(|_| bad())?.take(200 * 1024 * 1024).read_to_string(&mut raw).map_err(|_| bad())?;
    let v: Value = serde_json::from_str(&raw)?;
    let mut out = vec![];
    let arr = |v: &Value| v.as_array().cloned().unwrap_or_default();
    for it in arr(&v["accounts"]).iter().flat_map(|a| arr(&a["vaults"])).flat_map(|v| arr(&v["items"])) {
        let s = |v: &Value| v.as_str().unwrap_or("").to_string();
        let kind = match it["categoryUuid"].as_str().unwrap_or("") {
            "001" => "login", "002" => "card", "003" => "note", "004" => "identity", "005" => "password",
            "006" => "document", "100" => "software", "101" => "bank", "102" => "database", "103" => "license",
            "106" => "passport", "107" => "membership", "109" => "wifi", "110" => "server", "111" => "email",
            "112" => "api", "114" => "ssh", "115" => "crypto", _ => "note",
        };
        let (ov, de) = (&it["overview"], &it["details"]);
        let mut i = Item::default();
        i.kind = kind.into();
        i.title = s(&ov["title"]);
        i.favorite = it["favIndex"].as_i64().unwrap_or(0) > 0;
        i.tags = arr(&ov["tags"]).iter().map(s).collect();
        i.notes = s(&de["notesPlain"]);
        i.urls = arr(&ov["urls"]).iter().map(|u| s(&u["url"])).collect();
        if i.urls.is_empty() && !s(&ov["url"]).is_empty() {
            i.urls.push(s(&ov["url"]));
        }
        for f in arr(&de["loginFields"]) {
            match f["designation"].as_str() {
                Some("username") => i.set_field("username", "用户名", "text", &s(&f["value"])),
                Some("password") => i.set_field("password", "密码", "secret", &s(&f["value"])),
                _ => {}
            }
        }
        if !s(&de["password"]).is_empty() {
            i.set_field("password", "密码", "secret", &s(&de["password"]));
        }
        for sec in arr(&de["sections"]) {
            for f in arr(&sec["fields"]) {
                let Some((k, val)) = f["value"].as_object().and_then(|o| o.iter().next()) else { continue };
                let (fk, text) = match k.as_str() {
                    "concealed" => ("secret", s(val)),
                    "totp" => ("otp", s(val)),
                    "email" => ("email", val.as_str().map(String::from).unwrap_or_else(|| s(&val["email_address"]))),
                    "phone" => ("phone", s(val)),
                    "url" => ("url", s(val)),
                    "monthYear" => ("month", val.as_i64().map(|n| format!("{:04}-{:02}", n / 100, n % 100)).unwrap_or_default()),
                    "date" => ("date", val.as_i64().map(ymd).unwrap_or_default()),
                    "sshKey" => ("secret", s(&val["privateKey"])),
                    "address" => ("multiline", ["street", "city", "state", "zip", "country"].iter().map(|k| s(&val[*k])).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ")),
                    _ => ("text", val.as_str().map(String::from).unwrap_or_else(|| if val.is_null() || val.is_object() { String::new() } else { val.to_string() })),
                };
                if text.is_empty() {
                    continue;
                }
                if k == "sshKey" {
                    if let Ok(k) = crate::ssh::import(&text, "", &i.title) {
                        i.fields.extend(k.fields.iter().cloned());
                        continue;
                    }
                }
                let id = match (kind, f["id"].as_str().unwrap_or("")) {
                    ("card", "ccnum") => "number", ("card", "cardholder") => "holder", ("card", "expiry") => "expires",
                    (_, "cvv") => "cvv", (_, "pin") => "pin", ("bank", "accountNo") => "account", ("bank", "bankName") => "bank",
                    ("wifi", "network_name") => "ssid", ("wifi", "wireless_password") => "password",
                    ("server" | "database", "url" | "hostname") => "host", (_, "username") => "username", (_, "password") => "password",
                    _ => "",
                };
                let id = if id.is_empty() { uuid::Uuid::new_v4().simple().to_string() } else { id.to_string() };
                let mut nf = Field::new(&id, &s(&f["title"]), fk, &text);
                nf.section = s(&sec["title"]);
                i.fields.push(nf);
            }
        }
        i.password_history = arr(&de["passwordHistory"]).iter().map(|p| OldPassword { value: s(&p["value"]), at: p["time"].as_u64().unwrap_or(0) * 1000 }).collect();
        out.push(i);
    }
    Ok(out)
}
/// 系统凭据交换给的是 PKCS#8，库里统一存 32 字节标量
fn normalize_passkey(p: &mut Passkey) -> Result<()> {
    use p256::pkcs8::DecodePrivateKey;
    let raw = zeroize::Zeroizing::new(crate::crypto::unb64url(&p.private_key)?);
    if raw.len() != 32 {
        let k = p256::SecretKey::from_pkcs8_der(&raw).map_err(|_| Error::new("passkey", format!("{} 的通行密钥不是 P-256，无法导入", p.rp_id)))?;
        p.private_key = crate::crypto::b64url(&k.to_bytes());
    }
    Ok(())
}
fn ymd(unix: i64) -> String {
    let z = unix.div_euclid(86400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{m:02}-{d:02}", yoe + era * 400 + (m <= 2) as i64)
}

impl Core {
    /// 内容完全一样的条目不重复导入；返回 (导入, 跳过, 无法识别的通行密钥)
    pub fn import(&mut self, items: Vec<Item>) -> Result<(usize, usize, usize)> {
        // 验证码和通行密钥也算内容，否则同名条目会被误当成重复而丢掉
        let extra = |i: &Item| {
            let mut v: Vec<String> = i.passkeys.iter().map(|p| p.credential_id.clone()).collect();
            v.sort();
            if let Some(o) = i.otp() { v.push(crate::totp::Totp::parse(o).map(|t| t.identity()).unwrap_or_else(|_| o.into())); }
            if i.kind != "login" { v.extend(["number", "public_key", "ssid", "account"].iter().filter_map(|f| i.field(f)).map(String::from)); }
            v
        };
        let key = |i: &Item| {
            // 银行卡只看卡号：名字改过也算同一张，名字相同的不同卡都要留
            let card: String = i.field("number").filter(|_| i.kind == "card").unwrap_or("").chars().filter(|c| c.is_ascii_digit()).collect();
            if !card.is_empty() {
                return ("card".into(), String::new(), vec![], String::new(), card, String::new(), vec![]);
            }
            (i.kind.clone(), i.title.clone(), i.urls.clone(), i.username().to_string(), i.field("password").unwrap_or("").to_string(), i.notes.clone(), extra(i))
        };
        let mut seen: std::collections::HashSet<_> = self.items()?.filter(|i| i.trashed.is_none()).map(key).collect();
        let (mut n, mut skipped, mut bad) = (0, 0, 0);
        for mut i in items {
            i.id.clear();
            // 一个读不懂的通行密钥不该让整批都导不进来，但要告诉用户
            let before = i.passkeys.len();
            i.passkeys.retain_mut(|p| normalize_passkey(p).is_ok());
            bad += before - i.passkeys.len();
            if i.passkeys.is_empty() && before > 0 && i.fields.iter().all(|f| f.value.is_empty()) && i.notes.is_empty() {
                continue;
            }
            if seen.insert(key(&i)) {
                self.save(i)?;
                n += 1;
            } else {
                skipped += 1;
            }
        }
        Ok((n, skipped, bad))
    }
    pub fn export_csv(&self) -> Result<Vec<u8>> {
        let mut w = csv::Writer::from_writer(vec![]);
        let bad = |e: csv::Error| Error::new("export", e.to_string());
        w.write_record(["Title", "URL", "Username", "Password", "Notes", "OTPAuth"]).map_err(bad)?;
        for i in self.items()?.filter(|i| i.active() && (i.kind == "login" || i.kind == "otp")) {
            w.write_record([i.name().as_str(), i.urls.first().map_or("", String::as_str), i.username(), i.field("password").unwrap_or(""), &i.notes, i.otp().unwrap_or("")]).map_err(bad)?;
        }
        w.into_inner().map_err(|e| Error::new("export", e.to_string()))
    }
    pub fn export_json(&self) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec_pretty(&self.items()?.filter(|i| !i.hidden()).collect::<Vec<_>>())?)
    }
}
