//! 客户端唯一入口：JSON 进、JSON 出。
use crate::{agent, backup, bridge, crypto::*, error::*, generator, matching, passkey::NewPasskey, portable, smb, ssh, store::now_ms, templates, totp::Totp, transfer, vault::Core, watchtower};
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};
use std::{collections::HashMap, os::unix::{fs::PermissionsExt, net::UnixListener}, path::Path, sync::{mpsc, Arc, Mutex, MutexGuard}, time::Duration};

type Emit = Box<dyn Fn(&str) + Send + Sync>;

pub struct Shared {
    core: Mutex<Core>,
    emit: Mutex<Option<Emit>>,
    approvals: Mutex<HashMap<String, mpsc::Sender<bool>>>,
}

fn st<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().ok_or_else(|| Error::new("format", format!("缺少参数 {k}")))
}
fn opt<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or("")
}
fn de<T: DeserializeOwned>(v: &Value) -> Result<T> {
    Ok(serde_json::from_value(v.clone())?)
}
fn val(v: impl Serialize) -> Result<Value> {
    Ok(serde_json::to_value(v)?)
}

impl Shared {
    pub fn open(dir: impl AsRef<Path>) -> Result<Arc<Self>> {
        Ok(Arc::new(Shared { core: Mutex::new(Core::new(dir)?), emit: Mutex::new(None), approvals: Mutex::new(HashMap::new()) }))
    }
    pub fn core(&self) -> MutexGuard<'_, Core> {
        self.core.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn on_event(&self, f: Option<Emit>) {
        *self.emit.lock().unwrap() = f;
    }
    pub fn emit(&self, v: Value) {
        if let Some(f) = &*self.emit.lock().unwrap() {
            f(&v.to_string());
        }
    }
    /// 请用户确认；没有界面或 60 秒无回应都视为拒绝
    pub fn approve(&self, mut v: Value) -> bool {
        let id = human_code(12);
        let (tx, rx) = mpsc::channel();
        self.approvals.lock().unwrap().insert(id.clone(), tx);
        v["event"] = json!("approval");
        v["id"] = json!(id);
        self.emit(v);
        let ok = rx.recv_timeout(Duration::from_secs(60)).unwrap_or(false);
        self.approvals.lock().unwrap().remove(&id);
        ok
    }

    fn listen(self: &Arc<Self>, path: &str, f: fn(Arc<Shared>, std::os::unix::net::UnixStream)) -> Result<()> {
        let _ = std::fs::remove_file(path);
        let l = UnixListener::bind(path)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        let me = self.clone();
        std::thread::spawn(move || {
            for c in l.incoming().flatten() {
                let me = me.clone();
                std::thread::spawn(move || f(me, c));
            }
        });
        Ok(())
    }

    pub fn call(self: &Arc<Self>, req: &str) -> String {
        let r = serde_json::from_str::<Value>(req).map_err(Error::from).and_then(|v| self.run(&v));
        match r {
            Ok(v) => json!({ "ok": v }),
            Err(e) => json!({"error": {"code": e.code, "msg": e.msg}}),
        }
        .to_string()
    }

    fn run(self: &Arc<Self>, q: &Value) -> Result<Value> {
        let done = Ok(json!({}));
        match opt(q, "op") {
            // 不需要占用核心锁的
            "approval" => {
                if let Some(tx) = self.approvals.lock().unwrap().remove(st(q, "id")?) {
                    let _ = tx.send(q["allow"] == true);
                }
                return done;
            }
            "serve_bridge" => { self.listen(st(q, "path")?, bridge::serve)?; return done; }
            "serve_agent" => { self.listen(st(q, "path")?, agent::serve)?; return done; }
            "templates" => return Ok(templates::all()),
            "generate" => {
                let p = generator::generate(&de(&q["recipe"])?)?;
                let (score, guesses) = generator::strength(&p);
                return Ok(json!({"password": p, "score": score, "guesses": guesses}));
            }
            "strength" => {
                let (score, guesses) = generator::strength(st(q, "password")?);
                return Ok(json!({"score": score, "guesses": guesses}));
            }
            "totp" => {
                let t = Totp::parse(st(q, "secret")?)?;
                let now = now_ms() / 1000;
                return Ok(json!({"code": t.at(now), "next": t.at(now + t.period), "period": t.period, "left": t.period - now % t.period}));
            }
            "backup_inspect" => return backup::inspect(&unb64(st(q, "data")?)?),
            "portable_inspect" => return portable::inspect(&unb64(st(q, "data")?)?),
            "ssh_generate" => return val(ssh::generate(opt(q, "alg"), opt(q, "comment"))?),
            "ssh_import" => return val(ssh::import(st(q, "pem")?, opt(q, "passphrase"), opt(q, "title"))?),
            // 只在读写设置时短暂占锁，联网期间不占
            "smb_get" => {
                let t: Option<smb::Target> = self.core().local_get("smb")?.filter(|v| !v.is_null()).map(serde_json::from_value).transpose()?;
                return Ok(t.map_or(json!({"url": "", "user": ""}), |t| json!({"url": t.url, "user": t.user})));
            }
            "smb_set" => {
                let old: Option<smb::Target> = self.core().local_get("smb")?.filter(|v| !v.is_null()).map(serde_json::from_value).transpose()?;
                let mut t = smb::Target { url: st(q, "url")?.trim().into(), user: st(q, "user")?.trim().into(), password: st(q, "password")?.into() };
                if t.password.is_empty() {
                    match old.filter(|o| smb::same_server(o, &t.url, &t.user)) {
                        Some(o) => t.password = o.password,
                        None => return err("smb", "请输入密码"),
                    }
                }
                smb::test(&t)?;
                self.core().local_set("smb", &serde_json::to_value(&t)?)?;
                return done;
            }
            "smb_clear" => { self.core().local_set("smb", &Value::Null)?; return done; }
            "smb_put" => {
                let t: Option<smb::Target> = self.core().local_get("smb")?.filter(|v| !v.is_null()).map(serde_json::from_value).transpose()?;
                let Some(t) = t else { return err("smb", "还没有设置服务器") };
                smb::upload(&t, st(q, "name")?, st(q, "mine")?, &unb64(st(q, "data")?)?)?;
                return done;
            }
            _ => {}
        }
        let mut c = self.core();
        let c = &mut *c;
        match opt(q, "op") {
            "status" => c.status(),
            "host" => { c.host = st(q, "id")?.into(); done }
            // 离开时没写完的编辑，加密存在本机
            "draft_put" => { c.local_set("draft", &q["draft"])?; done }
            "draft_take" => {
                let d = c.local_get("draft")?.unwrap_or(Value::Null);
                if !d.is_null() { c.local_set("draft", &Value::Null)?; }
                Ok(json!({"draft": d}))
            }
            "create" => { c.create(st(q, "password")?, opt(q, "name"), opt(q, "platform"))?; c.status() }
            "unlock" => { c.unlock(st(q, "password")?)?; c.status() }
            // 供 Secure Enclave 封装使用：客户端解开封装后把 VK 交回来
            "unlock_key" => { c.status()?; c.enter(Key::from_slice(&zeroize::Zeroizing::new(unb64(st(q, "key")?)?))?)?; c.status() }
            "export_key" => { c.verify_password(st(q, "password")?)?; Ok(json!(b64(c.unlocked()?.keys.vk.bytes()))) }
            // 仅在刚创建/加入/恢复、用户已证明身份的那一刻由客户端调用
            "session_key" => Ok(json!(b64(c.unlocked()?.keys.vk.bytes()))),
            "unlock_recovery" => { c.unlock_recovery(st(q, "code")?, st(q, "password")?)?; c.status() }
            "verify" => { c.verify_password(st(q, "password")?)?; done }
            "change_password" => { c.change_password(st(q, "old")?, st(q, "new")?)?; done }
            "create_recovery" => Ok(json!(c.create_recovery()?)),
            "lock" => { c.lock(); done }
            "erase" => { c.erase()?; done }
            "refresh" => Ok(json!(c.refresh(false)?)),

            "list" => {
                let o = c.unlocked()?;
                Ok(o.heads.values().filter(|h| !h.item.hidden()).map(|h| {
                    let i = &h.item;
                    let sites: Vec<&str> = i.registrations.iter().map(|r| r.site.as_str()).collect();
                    // 供搜索；不含任何敏感字段
                    let name = i.name();
                    let search = [name.as_str(), i.username(), &i.urls.join(" "), &i.tags.join(" "), &sites.join(" ")].join(" ").to_lowercase();
                    json!({"id": i.id, "kind": i.kind, "title": name, "icon": i.icon, "color": i.color, "subtitle": i.subtitle(), "favorite": i.favorite,
                        "trashed": i.trashed, "tags": i.tags, "url": i.urls.first(), "updated": i.updated, "created": i.created,
                        "otp": i.otp().is_some(), "passkey": !i.passkeys.is_empty(), "conflict": h.conflict,
                        "search": search})
                }).collect())
            }
            "get" => {
                let id = st(q, "id")?;
                let h = c.unlocked()?.heads.get(id).ok_or_else(|| Error::new("not_found", "找不到这个条目"))?;
                let mut item = serde_json::to_value(&h.item)?;
                // 存回来时带上它，核心才知道编辑者看过哪些修改
                item["base"] = json!(h.leaves);
                item["name"] = json!(h.item.name());
                Ok(json!({"item": item, "conflict": h.conflict}))
            }
            "save" => {
                let base: Option<Vec<String>> = de(&q["item"]["base"])?;
                Ok(json!(c.save_from(de(&q["item"])?, base)?))
            }
            "purge" => { c.purge(st(q, "id")?)?; done }
            "history" => val(c.history(st(q, "id")?)?),
            "email_suggestions" => val(c.email_suggestions(st(q, "id")?)?),
            // 反查：哪些邮箱记录里登记了这个条目
            "registered_in" => {
                let id = st(q, "id")?;
                Ok(c.items()?.filter(|i| i.active() && i.registrations.iter().any(|r| r.item == id)).map(|i| json!({"id": i.id, "title": i.name()})).collect())
            }
            "attach" => { c.attach_file(st(q, "id")?, st(q, "name")?, opt(q, "mime"), &unb64(st(q, "data")?)?)?; done }
            "file" => Ok(json!(b64(&c.read_file(st(q, "id")?)?))),

            "icon_get" => {
                let url = st(q, "url")?;
                let hosts = matching::icon_hosts(url);
                let v = match hosts.first() { Some(h) => c.icon(h)?, None => None };
                Ok(json!({"hosts": hosts, "at": v.as_ref().map(|v| v.0), "data": v.map(|v| b64(&v.1))}))
            }
            "icon_put" => {
                if let Some(h) = matching::icon_hosts(st(q, "url")?).first() { c.set_icon(h, &unb64(opt(q, "data"))?)? }
                done
            }
            "combine" => { c.combine(st(q, "into")?, st(q, "from")?)?; done }
            "watchtower" => c.watchtower(),
            "breach_prefixes" => val(c.breach_prefixes()?),
            "breach_apply" => { c.breach_apply(q["ranges"].as_object().ok_or_else(|| Error::new("format", "缺少参数 ranges"))?)?; done }

            "backup" => Ok(json!(b64(&c.backup()?))),
            "restore" => { c.restore(&unb64(st(q, "data")?)?, st(q, "secret")?, q["recovery"] == true, opt(q, "name"), opt(q, "platform"))?; c.status() }
            "import" => {
                let d = unb64(st(q, "data")?)?;
                let items = if opt(q, "format") == "items" { serde_json::from_slice(&d)? } else { transfer::parse_any(&d)? };
                let (n, skipped, bad) = c.import(items)?;
                Ok(json!({"imported": n, "skipped": skipped, "bad_passkeys": bad}))
            }
            "portable_export" => {
                let ids: Vec<String> = if q["ids"].is_null() { vec![] } else { de(&q["ids"])? };
                Ok(json!(b64(&c.portable_export(&ids, st(q, "password")?)?)))
            }
            "portable_import" => {
                let (n, skipped) = c.portable_import(&unb64(st(q, "data")?)?, st(q, "password")?)?;
                Ok(json!({"imported": n, "skipped": skipped}))
            }
            "export" => Ok(json!(b64(&if opt(q, "format") == "json" { c.export_json()? } else { c.export_csv()? }))),

            "devices" => {
                let me = c.store()?.device_id()?;
                Ok(c.items()?.filter(|i| i.kind == "_device" && i.data["revoked"] != true)
                    .map(|i| json!({"id": i.id, "name": if i.title.trim().is_empty() { "未命名设备" } else { &i.title }, "platform": i.data["platform"], "me": i.id == me, "added": i.created})).collect())
            }
            "device_revoke" => {
                let mut i = c.get(st(q, "id")?)?.clone();
                if i.kind != "_device" || i.id == c.store()?.device_id()? { return err("format", "不能移除这台设备"); }
                i.data["revoked"] = json!(true);
                c.save(i)?;
                done
            }
            "pair_begin" => c.pair_begin(),
            "pair_cancel" => { c.offer = None; done }
            "beacon" => c.beacon(),
            "beacon_check" => Ok(json!(c.beacon_check(st(q, "n")?, st(q, "t")?)?)),
            "session_dial" => {
                let join = match q["code"].as_str() { Some(code) => Some((code, opt(q, "name"), opt(q, "platform"))), None => None };
                let (id, s) = c.session_dial(join)?;
                Ok(json!({"session": id, "step": s}))
            }
            "session_accept" => Ok(json!(c.session_accept()?)),
            "session_feed" => val(c.session_feed(q["session"].as_u64().unwrap_or(0), &unb64(st(q, "data")?)?)?),
            "session_close" => { c.session_close(q["session"].as_u64().unwrap_or(0)); done }

            // 系统自动填充要用到的索引：只有域名和用户名
            "identities" => Ok(c.items()?.filter(|i| i.active() && !i.hidden()).map(|i| json!({
                "id": i.id, "username": i.username(), "urls": if i.kind == "login" || i.kind == "otp" { i.urls.clone() } else { vec![] }, "title": i.name(),
                "password": i.kind == "login" && i.field("password").is_some(), "otp": (i.kind == "login" || i.kind == "otp") && i.otp().is_some(),
                "passkeys": i.passkeys.iter().map(|p| json!({"credential_id": p.credential_id, "rp_id": p.rp_id, "user_name": p.user_name, "user_handle": p.user_handle})).collect::<Vec<_>>()
            })).collect()),
            "match" => {
                let sites: Vec<String> = de(&q["sites"])?;
                let mut v: Vec<(u8, &str)> = c.items()?.filter(|i| i.active() && (i.kind == "login" || (i.kind == "otp" && q["otp"] == true)))
                    .map(|i| (i.urls.iter().flat_map(|u| sites.iter().map(move |s| matching::score(u, s))).max().unwrap_or(0), i.id.as_str()))
                    .filter(|x| x.0 > 0).collect();
                v.sort_by(|a, b| b.0.cmp(&a.0));
                Ok(v.iter().map(|x| json!(x.1)).collect())
            }
            "passkey_create" => c.passkey_create(NewPasskey {
                rp_id: st(q, "rp_id")?, rp_name: opt(q, "rp_name"), user_handle: &unb64url(st(q, "user_handle")?)?,
                user_name: opt(q, "user_name"), user_display: opt(q, "user_display"), item: q["item"].as_str(),
                algs: &serde_json::from_value::<Vec<i32>>(q["algs"].clone()).unwrap_or_default(),
            }),
            "passkey_assert" => c.passkey_assert(st(q, "rp_id")?, st(q, "credential_id")?, &unb64url(st(q, "client_hash")?)?),

            "bridges" => Ok(bridge::tokens(c)?.iter().map(|t| json!({"name": t["name"], "at": t["at"], "id": t["hash"]})).collect()),
            "bridge_revoke" => {
                let id = st(q, "id")?;
                let v: Vec<Value> = bridge::tokens(c)?.into_iter().filter(|t| t["hash"] != id).collect();
                c.store()?.set_meta("bridge_tokens", &serde_json::to_vec(&v)?)?;
                done
            }
            "sha1" => { c.unlocked()?; Ok(json!(watchtower::sha1_hex(st(q, "value")?))) }
            other => err("unknown", format!("未知操作 {other}")),
        }
    }
}
