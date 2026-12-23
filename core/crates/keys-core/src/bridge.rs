//! 浏览器扩展的后端。扩展 → keys-bridge（原生消息）→ Unix 套接字 → 这里。
//!
//! 每条请求是一行 JSON。除配对外都必须带令牌；令牌只在用户把客户端上显示的
//! 6 位数字输入扩展后发放，本机只存它的哈希。`origin` 由扩展后台从浏览器取得，不信任网页自报。
use crate::{api::Shared, crypto::*, error::*, generator, matching, model::*, passkey::NewPasskey, store::now_ms, totp::Totp, vault::Core};
use rand::Rng;
use serde_json::{json, Value};
use std::{io::{BufRead, BufReader, Read, Write}, os::unix::net::UnixStream, sync::Arc};

const MAX_LINE: u64 = 1024 * 1024;

pub fn serve(shared: Arc<Shared>, c: UnixStream) {
    let Ok(mut w) = c.try_clone() else { return };
    let mut r = BufReader::new(c);
    loop {
        let mut line = String::new();
        match r.by_ref().take(MAX_LINE).read_line(&mut line) {
            Ok(n) if n > 0 && line.ends_with('\n') => {}
            _ => return,
        }
        let req: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
        let mut resp = match handle(&shared, &req) {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": {"code": e.code, "msg": e.msg}}),
        };
        resp["id"] = req["id"].clone();
        if w.write_all(format!("{resp}\n").as_bytes()).is_err() {
            return;
        }
    }
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn row(i: &Item) -> Value {
    json!({"id": i.id, "kind": i.kind, "title": i.name(), "subtitle": i.subtitle(), "url": i.urls.first(),
        "favorite": i.favorite, "otp": i.otp().is_some(), "passkey": !i.passkeys.is_empty()})
}

pub fn handle(shared: &Shared, req: &Value) -> Result<Value> {
    let cmd = s(req, "cmd");
    let mut core = shared.core();
    core.refresh(false)?;
    match cmd {
        "pair_request" => {
            core.unlocked().map_err(|e| { shared.emit(json!({"event": "unlock", "reason": "浏览器扩展请求连接"})); e })?;
            // 一个码在有效期内不能被反复刷新，否则尝试次数限制形同虚设
            if core.bridge_code.as_ref().is_some_and(|(_, _, exp)| *exp > now_ms()) {
                return Ok(json!({"pending": true}));
            }
            let code = format!("{:06}", rand::rngs::OsRng.gen_range(0..1_000_000));
            core.bridge_code = Some((code.clone(), 3, now_ms() + 120_000));
            shared.emit(json!({"event": "bridge_code", "code": code}));
            return Ok(json!({"pending": true}));
        }
        "pair_confirm" => {
            core.unlocked()?;
            let now = now_ms();
            let Some((code, tries, _)) = core.bridge_code.as_mut().filter(|(_, t, exp)| *exp > now && *t > 0) else {
                return err("pair_expired", "连接码已失效，请重新开始");
            };
            *tries -= 1;
            if !ct_eq(code.as_bytes(), s(req, "code").as_bytes()) {
                return err("pair_code", "连接码不正确");
            }
            core.bridge_code = None;
            let token = b64url(&random::<32>());
            let mut list = tokens(&core)?;
            list.push(json!({"hash": b64(&sha256(token.as_bytes())), "name": s(req, "name"), "at": now}));
            core.store()?.set_meta("bridge_tokens", &serde_json::to_vec(&list)?)?;
            shared.emit(json!({"event": "bridge_paired"}));
            return Ok(json!({"token": token}));
        }
        _ => {}
    }
    let hash = b64(&sha256(s(req, "token").as_bytes()));
    if !tokens(&core)?.iter().any(|t| ct_eq(s(t, "hash").as_bytes(), hash.as_bytes())) {
        return err("unpaired", "扩展还没有连接到 Keys");
    }
    match cmd {
        "status" => return core.status(),
        "unlock" => {
            if core.open.is_none() { shared.emit(json!({"event": "unlock", "reason": "浏览器扩展请求解锁"})); }
            return core.status();
        }
        "lock" => {
            core.lock();
            shared.emit(json!({"event": "locked"}));
            return Ok(json!({}));
        }
        // 生成密码不碰库，锁定时也能用
        "generate" => {
            let r: generator::Recipe = serde_json::from_value(req["recipe"].clone()).unwrap_or_default();
            let p = generator::generate(&r)?;
            return Ok(json!({"password": p, "score": generator::strength(&p).0}));
        }
        _ => {}
    }
    core.unlocked()?;
    let origin = s(req, "origin");
    match cmd {
        "list" => {
            let mut v: Vec<&Item> = core.items()?.filter(|i| i.active()).collect();
            v.sort_by(|a, b| b.favorite.cmp(&a.favorite).then_with(|| a.name().to_lowercase().cmp(&b.name().to_lowercase())));
            Ok(v.into_iter().map(row).collect())
        }
        "match" => {
            let mut v: Vec<(u8, &Item)> = core.items()?.filter(|i| i.active() && (i.kind == "login" || i.kind == "otp"))
                .map(|i| (i.urls.iter().map(|u| matching::score(u, origin)).max().unwrap_or(0), i)).filter(|x| x.0 > 0).collect();
            v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name().cmp(&b.1.name())));
            Ok(v.into_iter().map(|x| row(x.1)).collect())
        }
        // 弹窗里用户主动查看
        "item" => {
            let i = core.get(s(req, "item"))?;
            if i.hidden() { return err("not_found", "找不到这个条目"); }
            let mut v = serde_json::to_value(i)?;
            v["passkeys"] = i.passkeys.iter().map(|p| json!({"rp_id": p.rp_id, "user_name": p.user_name, "created": p.created})).collect();
            v["code"] = code(i);
            v["name"] = json!(i.name());
            Ok(v)
        }
        // 往网页里填：登录必须与来源匹配，否则拒绝
        "fill" => {
            let i = core.get(s(req, "item"))?;
            match i.kind.as_str() {
                "login" | "password" | "otp" => {
                    // 没存网址的密码不会自动匹配任何网站，但用户在弹窗里亲手选了就可以填。
                    // 存了网址的仍然必须匹配，亲手选也不行，这是防钓鱼的底线。
                    let picked = i.urls.is_empty() && req["picked"] == true;
                    if !picked && !i.urls.iter().any(|u| matching::score(u, origin) > 0) {
                        return err("origin", "这个登录不属于当前网站");
                    }
                    Ok(json!({"kind": "login", "username": i.username(), "password": i.field("password"), "code": code(i)}))
                }
                "card" | "identity" => Ok(json!({"kind": i.kind, "fields": i.fields.iter().filter(|f| f.id != "pin").map(|f| (f.id.clone(), json!(f.value))).collect::<serde_json::Map<_, _>>()})),
                _ => err("kind", "这个类别不能填充"),
            }
        }
        "save_check" => {
            let (u, p) = (s(req, "username"), s(req, "password"));
            let hit = core.items()?.filter(|i| i.active() && i.kind == "login" && i.urls.iter().any(|x| matching::score(x, origin) > 0))
                .find(|i| u.is_empty() || i.username().eq_ignore_ascii_case(u) || (i.username().is_empty() && i.field("password") == Some(p)));
            Ok(match hit {
                Some(i) if i.field("password") == Some(p) && (u.is_empty() || i.username().eq_ignore_ascii_case(u)) => json!({"action": "none"}),
                Some(i) => json!({"action": "update", "item": i.id, "title": i.name()}),
                None => json!({"action": "create"}),
            })
        }
        "save" => {
            let (u, p) = (s(req, "username"), s(req, "password"));
            if matching::host(origin).is_none() || p.is_empty() { return err("format", "没有可保存的内容"); }
            let mut i = match req["item"].as_str() {
                Some(id) => {
                    let i = core.get(id)?.clone();
                    if !i.urls.iter().any(|x| matching::score(x, origin) > 0) { return err("origin", "这个登录不属于当前网站"); }
                    i
                }
                None => {
                    let mut i = Item::default();
                    i.kind = "login".into();
                    i.title = matching::host(origin).map(|h| h.trim_start_matches("www.").to_string()).unwrap_or_default();
                    i.urls = vec![origin.into()];
                    i
                }
            };
            if !u.is_empty() { i.set_field("username", "用户名", "text", u); }
            i.set_field("password", "密码", "secret", p);
            let id = core.save(i)?;
            shared.emit(json!({"event": "changed"}));
            Ok(json!({"item": id}))
        }
        "passkey_list" => {
            let rp = s(req, "rp_id");
            if !matching::rp_allowed(origin, rp) { return err("origin", "网站请求了不属于它的通行密钥"); }
            let allowed: Vec<String> = serde_json::from_value(req["allowed"].clone()).unwrap_or_default();
            Ok(core.passkeys_for(rp, &allowed)?.iter().map(|(i, p)| json!({"item": i, "credential_id": p.credential_id, "user_name": p.user_name, "user_display": p.user_display})).collect())
        }
        "passkey_create" | "passkey_get" => {
            let rp = s(req, "rp_id").to_string();
            if !matching::rp_allowed(origin, &rp) { return err("origin", "网站请求了不属于它的通行密钥"); }
            let create = cmd == "passkey_create";
            if create {
                let excluded: Vec<String> = serde_json::from_value(req["excluded"].clone()).unwrap_or_default();
                if !excluded.is_empty() && !core.passkeys_for(&rp, &excluded)?.is_empty() {
                    return err("excluded", "这个账号已经有通行密钥了");
                }
            }
            drop(core); // 等用户确认时不能占着锁
            let detail = if create { s(req, "user_name").to_string() } else { origin.to_string() };
            if !shared.approve(json!({"kind": if create { "passkey_create" } else { "passkey_get" }, "title": rp, "detail": detail})) {
                return err("denied", "已取消");
            }
            // clientDataJSON 在这里生成，网页无法伪造 origin
            // 字段顺序由规范固定（type、challenge、origin、crossOrigin），不能交给会排序的 json!
            let client = format!(r#"{{"type":"webauthn.{}","challenge":{},"origin":{},"crossOrigin":false}}"#,
                if create { "create" } else { "get" }, json!(s(req, "challenge")), json!(origin));
            let mut core = shared.core();
            let mut v = if create {
                let v = core.passkey_create(NewPasskey {
                    rp_id: &rp, rp_name: s(req, "rp_name"), user_handle: &unb64url(s(req, "user_handle"))?,
                    user_name: s(req, "user_name"), user_display: s(req, "user_display"), item: None,
                    algs: &serde_json::from_value::<Vec<i32>>(req["algs"].clone()).unwrap_or_default(),
                })?;
                shared.emit(json!({"event": "changed"}));
                v
            } else {
                core.passkey_assert(&rp, s(req, "credential_id"), &sha256(client.as_bytes()))?
            };
            v["client_data"] = json!(b64url(client.as_bytes()));
            Ok(v)
        }
        _ => err("unknown", "不支持的命令"),
    }
}

fn code(i: &Item) -> Value {
    i.otp().and_then(|o| Totp::parse(o).ok()).map(|t| json!({"code": t.at(now_ms() / 1000), "period": t.period})).unwrap_or(Value::Null)
}
pub fn tokens(core: &Core) -> Result<Vec<Value>> {
    let Ok(st) = core.store() else { return Ok(vec![]) };
    Ok(st.meta("bridge_tokens")?.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default())
}
