//! 备份文件：一个文件里同时有「怎么解开」和「内容」。
//! 第一行是魔数，第二行是可读的 JSON（含主密码/恢复码封装），其余是密文。
//! 不依赖钥匙串、Secure Enclave 或任何账号；用 `keys` 命令行在任何系统上都能打开。
use crate::{crypto::*, error::*, store::*, vault::Core};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const MAGIC: &[u8] = b"KEYS-BACKUP 2\n";

#[derive(Serialize, Deserialize)]
struct Header {
    vault_id: String,
    created: u64,
    device: String,
    items: usize,
    envelopes: Envelopes,
}
#[derive(Serialize, Deserialize)]
struct Body {
    revs: Vec<Rev>,
    vector: Vector,
    blobs: Vec<Blob>,
}

fn split(data: &[u8]) -> Result<(Header, &[u8], &[u8])> {
    let bad = || Error::new("backup", "这不是 Keys 备份文件");
    if data.starts_with(b"KEYS-BACKUP 1\n") {
        return err("format", "这是旧加密格式的文件，当前版本无法打开");
    }
    let rest = data.strip_prefix(MAGIC).ok_or_else(bad)?;
    let n = rest.iter().position(|b| *b == b'\n').ok_or_else(bad)?;
    Ok((serde_json::from_slice(&rest[..n])?, &rest[..n], &rest[n + 1..]))
}

pub fn inspect(data: &[u8]) -> Result<Value> {
    let (h, _, _) = split(data)?;
    Ok(json!({"created": h.created, "device": h.device, "items": h.items, "recovery": h.envelopes.contains_key("recovery")}))
}

impl Core {
    pub fn backup(&self) -> Result<Vec<u8>> {
        self.mark()?;
        let (s, o) = (self.store()?, self.unlocked()?);
        let device = o.heads.get(&s.device_id()?).map(|h| h.item.title.clone()).unwrap_or_default();
        // 整份内容必须出自同一时刻
        let body = s.tx(|| {
            let mut blobs = vec![];
            for id in s.blob_ids()? {
                blobs.extend(s.blob_raw(&id)?);
            }
            Ok(Body { revs: s.all_revisions()?, vector: s.vector()?, blobs })
        })?;
        let mut plain = vec![];
        ciborium::into_writer(&body, &mut plain)?;
        let head = serde_json::to_vec(&Header {
            vault_id: s.vault_id.clone(), created: now_ms(), device,
            items: o.heads.values().filter(|h| !h.item.hidden()).count(), envelopes: s.envelopes()?,
        })?;
        // 头部作为附加数据参与认证，改动任何一处都会解密失败
        let ct = seal(&o.keys.vk.derive("backup"), &head, &plain);
        Ok([MAGIC, &head, b"\n", &ct].concat())
    }

    /// 恢复为一台「新设备」：换新的设备号，避免与旧设备的修订序号相撞
    pub fn restore(&mut self, data: &[u8], secret: &str, recovery: bool, name: &str, platform: &str) -> Result<()> {
        self.status()?;
        if self.store.is_some() {
            return err("exists", "本机已经有保险库，请先移除再恢复");
        }
        let (h, head, ct) = split(data)?;
        let kind = if recovery { "recovery" } else { "password" };
        let e = h.envelopes.get(kind).ok_or_else(|| Error::new("backup", "备份里没有对应的封装"))?;
        let vk = if recovery { e.unwrap(&h.vault_id, &normalize_code(secret))? } else { e.unwrap(&h.vault_id, secret)? };
        let body: Body = ciborium::from_reader(&open(&vk.derive("backup"), head, ct)?[..])?;
        let s = Store::create(&self.dir, &h.vault_id)?;
        let mut held = Held::new();
        for r in &body.revs {
            held.entry(r.device.clone()).or_default().push(r.seq);
        }
        held.values_mut().for_each(|v| v.sort());
        let all = Delta { revs: body.revs, vector: body.vector, held };
        let (ik, bk) = (vk.derive("item"), vk.derive("blob"));
        let r = s.tx(|| {
            s.merge_envelopes(&h.envelopes)?;
            s.merge(&ik, &all)?;
            body.blobs.iter().try_for_each(|b| s.blob_import(&bk, b))
        });
        if let Err(e) = r {
            drop(s);
            let _ = std::fs::remove_file(self.dir.join(DB_FILE));
            return Err(e);
        }
        self.store = Some(s);
        self.enter(vk)?;
        self.register_device(name, platform)
    }
}
