use crate::{crypto::*, error::*, model::*, store::*, sync};
use serde_json::{json, Value};
use std::{collections::{BTreeMap, HashMap}, path::{Path, PathBuf}};

pub struct Keys {
    pub vk: Key,
    pub item: Key,
    pub blob: Key,
    pub local: Key,
}
impl Keys {
    fn new(vk: Key) -> Self {
        Keys { item: vk.derive("item"), blob: vk.derive("blob"), local: vk.derive("local"), vk }
    }
}

pub struct Open {
    pub keys: Keys,
    pub heads: BTreeMap<String, Head>,
    seen: i64,
}

pub struct Core {
    pub dir: PathBuf,
    pub store: Option<Store>,
    pub open: Option<Open>,
    pub sessions: HashMap<u64, sync::Session>,
    pub next_session: u64,
    pub offer: Option<sync::Offer>,
    pub bridge_code: Option<(String, u8, u64)>,
    /// 客户端给出的本机标记；换了机器就会变。空表示不知道
    pub host: String,
}

/// 与数据库分开存放、不进系统备份的一份记录：这个数据库属于哪台设备、写到了第几条。
/// 合并依赖「同一设备的序号从不重复」，数据库被还原到旧状态或搬到别的机器时，靠它发现
#[derive(serde::Serialize, serde::Deserialize)]
struct Marker {
    device: String,
    seq: u64,
    host: String,
}

impl Core {
    pub fn new(dir: impl AsRef<Path>) -> Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&dir)?;
        let store = if Store::exists(&dir) { Some(Store::open(&dir)?) } else { None };
        Ok(Core { dir, store, open: None, sessions: HashMap::new(), next_session: 1, offer: None, bridge_code: None, host: String::new() })
    }

    /// 扩展与主程序是两个进程：另一个进程刚建好保险库时，这里补上连接
    fn attach(&mut self) -> Result<()> {
        if self.store.is_none() && Store::exists(&self.dir) {
            self.store = Some(Store::open(&self.dir)?);
        }
        Ok(())
    }
    pub fn store(&self) -> Result<&Store> {
        self.store.as_ref().ok_or_else(|| Error::new("no_vault", "还没有创建保险库"))
    }
    pub fn unlocked(&self) -> Result<&Open> {
        self.open.as_ref().ok_or_else(|| Error::new("locked", "保险库已锁定"))
    }
    pub fn status(&mut self) -> Result<Value> {
        self.attach()?;
        let Some(s) = &self.store else { return Ok(json!({"state": "empty"})) };
        Ok(json!({
            "state": if self.open.is_some() { "unlocked" } else { "locked" },
            "vault_id": s.vault_id,
            "device_id": s.device_id()?,
            "recovery": s.envelopes()?.contains_key("recovery"),
            "rejoin": s.meta("rejoin")?.is_some(),
        }))
    }

    pub fn create(&mut self, password: &str, device_name: &str, platform: &str) -> Result<()> {
        check_password(password)?;
        self.attach()?;
        if self.store.is_some() {
            return err("exists", "本机已经有保险库");
        }
        let vk = Key::random();
        let vault_id = uuid::Uuid::new_v4().simple().to_string();
        let store = Store::create(&self.dir, &vault_id)?;
        let made = (|| {
            store.put_envelope(Envelope::wrap(&vault_id, "password", password, &vk, store.tick(None)?)?)
        })();
        if let Err(e) = made {
            drop(store);
            let _ = std::fs::remove_file(self.dir.join(DB_FILE));
            return Err(e);
        }
        self.store = Some(store);
        self.enter(vk)?;
        self.register_device(device_name, platform)
    }

    /// 本机写入自己的设备名册；密钥对只在本机，公钥随名册同步给其他设备
    pub fn register_device(&mut self, name: &str, platform: &str) -> Result<()> {
        let (public, private) = sync::new_static()?;
        let o = self.unlocked()?;
        let s = self.store()?;
        s.set_meta("static", &seal(&o.keys.local, b"static", &private))?;
        let mut d = Item::default();
        d.id = s.device_id()?;
        d.kind = "_device".into();
        d.title = name.into();
        d.data = json!({ "pub": b64(&public), "platform": platform });
        self.save(d)?;
        Ok(())
    }
    pub fn static_private(&self) -> Result<Vec<u8>> {
        let raw = self.store()?.meta("static")?.ok_or_else(|| Error::new("storage", "缺少设备密钥"))?;
        Ok(open(&self.unlocked()?.keys.local, b"static", &raw)?.to_vec())
    }

    /// 任何一个封装解开后都走到这里；能解密内容才算真正解锁
    pub fn enter(&mut self, vk: Key) -> Result<()> {
        let s = self.store()?;
        let keys = Keys::new(vk);
        // 用一小段密文确认密钥正确，避免错误密钥写坏数据
        match s.meta("check")? {
            Some(c) => { open(&keys.local, b"check", &c).map_err(|_| Error::new("key", "密钥与保险库不匹配"))?; }
            None => s.set_meta("check", &seal(&keys.local, b"check", b"ok"))?,
        }
        self.settle()?;
        let s = self.store()?;
        let seen = s.data_version()?;
        let heads = s.heads(&keys.item)?;
        let old = match s.meta("moved")? {
            Some(id) => Some(heads.get(&String::from_utf8_lossy(&id).into_owned()).map(|h| (h.item.title.clone(), h.item.data["platform"].as_str().unwrap_or("").to_string())).unwrap_or_default()),
            None => None,
        };
        self.open = Some(Open { keys, heads, seen });
        if let Some((name, platform)) = old {
            self.register_device(&name, &platform)?;
            self.store()?.del_meta("moved")?;
        }
        Ok(())
    }

    fn marker_path(&self) -> PathBuf {
        self.dir.join("device").join("identity")
    }
    fn write_marker(&self, s: &Store) -> Result<()> {
        let device = s.device_id()?;
        let m = Marker { seq: s.vector()?.get(&device).copied().unwrap_or(0), device, host: self.host.clone() };
        let p = self.marker_path();
        std::fs::create_dir_all(p.parent().unwrap())?;
        let tmp = p.with_extension(uuid::Uuid::new_v4().simple().to_string());
        std::fs::write(&tmp, serde_json::to_vec(&m)?)?;
        std::fs::rename(&tmp, &p)?;
        Ok(())
    }
    /// 把写到第几条记下来。只要在别人看到这些序号之前记，就不会漏掉回退
    pub fn mark(&self) -> Result<()> {
        let s = self.store()?;
        s.tx(|| self.write_marker(s))
    }
    /// 在任何写入之前核对身份；对不上就换成新设备，旧序号永远不再使用
    fn settle(&self) -> Result<()> {
        let s = self.store()?;
        s.tx(|| {
            // 只有「没有这个文件」才算缺失，暂时读不到要报错，不能误判
            let m: Option<Marker> = match std::fs::read(self.marker_path()) {
                Ok(b) => serde_json::from_slice(&b).ok(),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(e.into()),
            };
            let device = s.device_id()?;
            let seq = s.vector()?.get(&device).copied().unwrap_or(0);
            let same = m.is_some_and(|m| m.device == device && m.seq <= seq && (m.host.is_empty() || self.host.is_empty() || m.host == self.host));
            if s.meta("bound")?.is_some() && !same {
                s.new_identity()?;
            }
            s.set_meta("bound", b"1")?;
            self.write_marker(s)
        })
    }
    /// 对方见过本机更大的序号：标记也一起被还原了。换新身份，并把旧身份写的最新内容重新发布一遍；
    /// 分不清哪些是还原后新写的，所以宁可多出冲突，也不丢内容
    pub fn rolled_back(&mut self) -> Result<()> {
        let (s, o) = (self.store()?, self.unlocked()?);
        let old = s.device_id()?;
        s.tx(|| {
            s.new_identity()?;
            for (id, h) in &o.heads {
                if *id != old && s.revisions(id)?.iter().any(|r| r.device == old && h.leaves.contains(&r.id)) {
                    s.append(&o.keys.item, id, Some(&h.item), Some(&h.leaves))?;
                }
            }
            self.write_marker(s)
        })?;
        let vk = Key::from_slice(o.keys.vk.bytes())?;
        self.enter(vk)
    }
    pub fn unlock(&mut self, password: &str) -> Result<()> {
        self.attach()?;
        let s = self.store()?;
        let env = s.envelopes()?;
        let e = env.get("password").ok_or_else(|| Error::new("storage", "缺少主密码封装"))?;
        let vk = e.unwrap(&s.vault_id, password)?;
        self.enter(vk)
    }
    pub fn unlock_recovery(&mut self, code: &str, new_password: &str) -> Result<()> {
        check_password(new_password)?;
        self.attach()?;
        let s = self.store()?;
        let env = s.envelopes()?;
        let e = env.get("recovery").ok_or_else(|| Error::new("recovery", "这个保险库没有设置恢复码"))?;
        let vk = e.unwrap(&s.vault_id, &normalize_code(code))?;
        self.enter(vk)?;
        self.set_password(new_password)
    }
    pub fn verify_password(&self, password: &str) -> Result<()> {
        let s = self.store()?;
        s.envelopes()?.get("password").ok_or_else(|| Error::new("storage", "缺少主密码封装"))?.unwrap(&s.vault_id, password).map(|_| ())
    }
    /// 新封装的时间戳必须晚于现有的，否则同步时会被旧的盖回去
    fn renew_envelope(&self, kind: &str, secret: &str) -> Result<()> {
        let (s, o) = (self.store()?, self.unlocked()?);
        s.tx(|| {
            let old = s.envelopes()?.get(kind).map(|e| e.stamp.clone());
            s.put_envelope(Envelope::wrap(&s.vault_id, kind, secret, &o.keys.vk, s.tick(old.as_deref())?)?)
        })
    }
    fn set_password(&self, new: &str) -> Result<()> {
        self.renew_envelope("password", new)
    }
    pub fn change_password(&mut self, old: &str, new: &str) -> Result<()> {
        check_password(new)?;
        self.verify_password(old)?;
        self.set_password(new)
    }
    pub fn create_recovery(&mut self) -> Result<String> {
        let code = human_code(32);
        self.renew_envelope("recovery", &normalize_code(&code))?;
        Ok(code)
    }
    pub fn lock(&mut self) {
        self.open = None;
        self.sessions.clear();
        self.offer = None;
        self.bridge_code = None;
    }
    pub fn erase(&mut self) -> Result<()> {
        self.lock();
        self.store = None;
        let p = self.dir.join(DB_FILE);
        if p.exists() {
            std::fs::remove_file(p)?;
        }
        Ok(())
    }

    /// 其他进程或同步写入后刷新内存；返回是否有变化
    pub fn refresh(&mut self, force: bool) -> Result<bool> {
        let Some(o) = &self.open else { return Ok(false) };
        let v = self.store()?.data_version()?;
        if !force && v == o.seen {
            return Ok(false);
        }
        let heads = self.store()?.heads(&o.keys.item)?;
        let o = self.open.as_mut().unwrap();
        o.heads = heads;
        o.seen = v;
        Ok(true)
    }

    // ---- 条目 ----
    pub fn items(&self) -> Result<impl Iterator<Item = &Item>> {
        Ok(self.unlocked()?.heads.values().map(|h| &h.item))
    }
    pub fn get(&self, id: &str) -> Result<&Item> {
        self.unlocked()?.heads.get(id).map(|h| &h.item).ok_or_else(|| Error::new("not_found", "找不到这个条目"))
    }
    pub fn save(&mut self, item: Item) -> Result<String> {
        self.save_from(item, None)
    }
    /// `base`：打开编辑时看到的叶子。没给就用内存里这份内容对应的叶子
    pub fn save_from(&mut self, mut item: Item, base: Option<Vec<String>>) -> Result<String> {
        let o = self.unlocked()?;
        let now = now_ms();
        if item.id.is_empty() {
            item.id = uuid::Uuid::new_v4().simple().to_string();
        }
        if item.created == 0 {
            item.created = now;
        }
        item.updated = now;
        item.tags.retain(|t| !t.trim().is_empty());
        item.urls.retain(|t| !t.trim().is_empty());
        for f in item.fields.iter_mut().filter(|f| f.id.is_empty()) {
            f.id = uuid::Uuid::new_v4().simple().to_string();
        }
        for r in &mut item.registrations {
            if r.id.is_empty() { r.id = uuid::Uuid::new_v4().simple().to_string() }
            if r.added == 0 { r.added = now }
        }
        if let Some(old) = o.heads.get(&item.id) {
            if let Some(p) = old.item.field("password") {
                if item.field("password") != Some(p) {
                    item.password_history.insert(0, OldPassword { value: p.into(), at: now });
                    item.password_history.truncate(20);
                }
            }
        }
        let s = self.store()?;
        let base = base.or_else(|| o.heads.get(&item.id).map(|h| h.leaves.clone()));
        let leaves = s.tx(|| {
            s.append(&o.keys.item, &item.id, Some(&item), base.as_deref())?;
            Ok(leaves(&s.revisions(&item.id)?))
        })?;
        let id = item.id.clone();
        self.open.as_mut().unwrap().heads.insert(id.clone(), Head { conflict: !item.hidden() && leaves.len() > 1, item, leaves });
        Ok(id)
    }
    pub fn purge(&mut self, id: &str) -> Result<()> {
        self.get(id)?;
        let s = self.store()?;
        s.tx(|| s.append(&self.unlocked()?.keys.item, id, None, None))?;
        self.open.as_mut().unwrap().heads.remove(id);
        Ok(())
    }
    pub fn history(&self, id: &str) -> Result<Vec<Value>> {
        let (s, o) = (self.store()?, self.unlocked()?);
        let mut out = vec![];
        for r in s.revisions(id)? {
            if let Some(i) = s.decrypt(&o.keys.item, &r)? {
                let dev = o.heads.get(&r.device).map(|h| h.item.title.clone()).unwrap_or_else(|| "未知设备".into());
                out.push(json!({"rev": r.id, "device": dev, "at": i.updated, "item": i}));
            }
        }
        Ok(out)
    }

    /// 库里用这个邮箱作为账号、但还没有记进注册列表的条目
    pub fn email_suggestions(&self, id: &str) -> Result<Vec<Value>> {
        let mail = self.get(id)?;
        let addr = mail.field("username").unwrap_or("").trim().to_lowercase();
        if addr.is_empty() {
            return Ok(vec![]);
        }
        Ok(self.items()?
            .filter(|i| i.active() && i.id != mail.id && i.kind != "email" && !mail.registrations.iter().any(|r| r.item == i.id))
            .filter(|i| i.fields.iter().any(|f| f.kind != "secret" && f.value.trim().to_lowercase() == addr)
                || i.passkeys.iter().any(|p| p.user_name.trim().to_lowercase() == addr))
            .map(|i| json!({"item": i.id, "site": i.name(), "url": i.urls.first().cloned().unwrap_or_default(),
                "passkey": i.passkeys.first().filter(|_| i.field("password").is_none()).map(|p| p.credential_id.clone()).unwrap_or_default()}))
            .collect())
    }

    pub fn attach_file(&mut self, id: &str, name: &str, mime: &str, data: &[u8]) -> Result<()> {
        if data.len() > 25 * 1024 * 1024 {
            return err("too_large", "单个附件不能超过 25 MB");
        }
        let mut item = self.get(id)?.clone();
        let s = self.store()?;
        let blob = s.blob_put(&self.unlocked()?.keys.blob, id, data)?;
        item.attachments.push(Attachment { id: blob, name: name.into(), mime: mime.into(), size: data.len() as u64 });
        self.save(item)?;
        Ok(())
    }
    pub fn read_file(&self, blob: &str) -> Result<Vec<u8>> {
        self.store()?.blob_get(&self.unlocked()?.keys.blob, blob)
    }

    // ---- 本机加密的小段状态（不同步）----
    /// 网站图标缓存：只在本机，连域名也不以明文出现。空内容表示「找过，没有」
    fn icon_key(&self, host: &str) -> Result<String> {
        Ok(format!("icon.{}", b64url(&mac(&self.unlocked()?.keys.local, format!("icon:{host}").as_bytes()))))
    }
    pub fn icon(&self, host: &str) -> Result<Option<(u64, Vec<u8>)>> {
        let k = self.icon_key(host)?;
        let Some(raw) = self.store()?.meta(&k)? else { return Ok(None) };
        let d = open(&self.unlocked()?.keys.local, k.as_bytes(), &raw)?;
        let Some((at, img)) = d.split_first_chunk::<8>() else { return Ok(None) };
        Ok(Some((u64::from_be_bytes(*at), img.to_vec())))
    }
    pub fn set_icon(&self, host: &str, img: &[u8]) -> Result<()> {
        if img.len() > 256 * 1024 { return err("format", "图标太大"); }
        let k = self.icon_key(host)?;
        let d = [&now_ms().to_be_bytes()[..], img].concat();
        self.store()?.set_meta(&k, &seal(&self.unlocked()?.keys.local, k.as_bytes(), &d))
    }
    pub fn local_get(&self, k: &str) -> Result<Option<Value>> {
        let Some(raw) = self.store()?.meta(&format!("local.{k}"))? else { return Ok(None) };
        Ok(Some(serde_json::from_slice(&open(&self.unlocked()?.keys.local, k.as_bytes(), &raw)?)?))
    }
    pub fn local_set(&self, k: &str, v: &Value) -> Result<()> {
        self.store()?.set_meta(&format!("local.{k}"), &seal(&self.unlocked()?.keys.local, k.as_bytes(), &serde_json::to_vec(v)?))
    }
}

pub fn check_password(p: &str) -> Result<()> {
    if p.chars().count() < 8 {
        return err("weak_password", "主密码至少需要 8 个字符");
    }
    Ok(())
}
