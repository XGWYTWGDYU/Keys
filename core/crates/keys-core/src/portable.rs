//! 自有导出格式 .keysexport：把完整条目（含通行密钥私钥、附件、邮箱注册记录）搬到任意一个 Keys 库。
//!
//! 与备份的区别：备份是整个保险库的原样快照，用主密码打开；导出是一组条目，
//! 用单独设置的密码加密，可以并入另一个已有的保险库，也可以只含选中的几条。
use crate::{crypto::*, error::*, model::*, store::now_ms, vault::Core};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;

const MAGIC: &[u8] = b"KEYS-EXPORT 2\n";

#[derive(Serialize, Deserialize)]
struct Header {
    kdf: Envelope,
    created: u64,
    items: usize,
    passkeys: usize,
}
#[derive(Serialize, Deserialize)]
struct Body {
    /// 条目用 JSON，方便以后加字段时新旧版本互通
    items: String,
    files: Vec<File>,
}
#[derive(Serialize, Deserialize)]
struct File {
    id: String,
    #[serde(with = "serde_bytes")]
    data: Vec<u8>,
}

fn split(data: &[u8]) -> Result<(Header, &[u8], &[u8])> {
    let bad = || Error::new("import", "这不是 Keys 导出文件");
    if data.starts_with(b"KEYS-EXPORT 1\n") {
        return err("format", "这是旧加密格式的文件，当前版本无法打开");
    }
    let rest = data.strip_prefix(MAGIC).ok_or_else(bad)?;
    let n = rest.iter().position(|b| *b == b'\n').ok_or_else(bad)?;
    Ok((serde_json::from_slice(&rest[..n])?, &rest[..n], &rest[n + 1..]))
}
pub fn is_export(data: &[u8]) -> bool {
    data.starts_with(MAGIC)
}
pub fn inspect(data: &[u8]) -> Result<Value> {
    let h = split(data)?.0;
    Ok(json!({"created": h.created, "items": h.items, "passkeys": h.passkeys}))
}

fn same(a: &Item, b: &Item) -> bool {
    let norm = |i: &Item| {
        let mut i = i.clone();
        (i.id, i.created, i.updated) = Default::default();
        for f in &mut i.attachments { f.id.clear() }
        i
    };
    norm(a) == norm(b)
}

impl Core {
    /// `ids` 为空表示全部（不含废纸篓）
    pub fn portable_export(&self, ids: &[String], password: &str) -> Result<Vec<u8>> {
        crate::vault::check_password(password).map_err(|_| Error::new("weak_password", "导出密码至少需要 8 个字符"))?;
        let items: Vec<&Item> = self.items()?.filter(|i| !i.hidden() && i.trashed.is_none() && (ids.is_empty() || ids.contains(&i.id))).collect();
        if items.is_empty() {
            return err("empty", "没有可导出的条目");
        }
        let mut files = vec![];
        for a in items.iter().flat_map(|i| &i.attachments) {
            files.push(File { id: a.id.clone(), data: self.read_file(&a.id)? });
        }
        let key = Key::random();
        let head = serde_json::to_vec(&Header {
            kdf: Envelope::wrap("export", "export", password, &key, String::new())?, created: now_ms(),
            items: items.len(), passkeys: items.iter().map(|i| i.passkeys.len()).sum(),
        })?;
        let mut plain = zeroize::Zeroizing::new(vec![]);
        ciborium::into_writer(&Body { items: serde_json::to_string(&items)?, files }, &mut *plain)?;
        Ok([MAGIC, &head, b"\n", &seal(&key.derive("export"), &head, &plain)].concat())
    }

    /// 并入当前保险库。完全相同的跳过；编号相同但内容不同的作为新条目保留，绝不覆盖。
    pub fn portable_import(&mut self, data: &[u8], password: &str) -> Result<(usize, usize)> {
        self.unlocked()?;
        let (h, head, ct) = split(data)?;
        let key = h.kdf.unwrap("export", password).map_err(|e| if e.code == "wrong_password" { Error::new(e.code, "导出密码不正确") } else { e })?;
        let body: Body = ciborium::from_reader(&open(&key.derive("export"), head, ct)?[..])?;
        let items: Vec<Item> = serde_json::from_str(&body.items)?;
        let files: HashMap<String, Vec<u8>> = body.files.into_iter().map(|f| (f.id, f.data)).collect();

        let mut ids: HashMap<String, String> = HashMap::new();
        let mut fresh = vec![];
        let mut skipped = 0;
        for i in items.into_iter().filter(|i| !i.hidden()) {
            if let Some(dup) = self.items()?.find(|e| e.trashed.is_none() && (same(e, &i)
                || (!i.passkeys.is_empty() && e.passkeys == i.passkeys && e.fields == i.fields))) {
                ids.insert(i.id.clone(), dup.id.clone());
                skipped += 1;
                continue;
            }
            let id = if self.get(&i.id).is_ok() || i.id.len() != 32 { uuid::Uuid::new_v4().simple().to_string() } else { i.id.clone() };
            ids.insert(i.id.clone(), id);
            fresh.push(i);
        }
        let n = fresh.len();
        for mut i in fresh {
            i.id = ids[&i.id].clone();
            // 关联的条目换了编号就跟着换；不在本次导入里的关联断开，只留文字
            for r in &mut i.registrations {
                if let Some(new) = ids.get(&r.item) {
                    r.item = new.clone();
                } else if self.get(&r.item).is_err() {
                    r.item.clear();
                    r.passkey.clear();
                }
            }
            for a in std::mem::take(&mut i.attachments) {
                if let Some(d) = files.get(&a.id) {
                    let id = self.store()?.blob_put(&self.unlocked()?.keys.blob, &i.id, d)?;
                    i.attachments.push(Attachment { id, ..a });
                }
            }
            self.save(i)?;
        }
        Ok((n, skipped))
    }
}
