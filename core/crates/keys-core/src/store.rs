//! 存储：一组只增不改的加密修订。当前内容 = 时间戳最大的修订。
//! 收下、清掉、冲突的判断都在 merge.rs，由 Verus 证明；这里负责把它们落到数据库。
use crate::{crypto::*, error::*, merge, model::Item};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, HashMap}, path::Path, time::{SystemTime, UNIX_EPOCH}};

pub const DB_FILE: &str = "vault.db";

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Rev {
    pub id: String,
    pub item: String,
    pub device: String,
    pub seq: u64,
    /// 混合逻辑时钟，定长十六进制，可直接按字符串比较
    pub stamp: String,
    /// 逗号分隔的父修订；没有子修订的叶子多于一个就是冲突
    pub parents: String,
    pub purge: bool,
    #[serde(with = "serde_bytes")]
    pub body: Vec<u8>,
}
impl Rev {
    fn aad(&self, vault: &str) -> Vec<u8> {
        format!("keys/rev/1|{vault}|{}|{}|{}|{}|{}|{}|{}", self.id, self.item, self.device, self.seq, self.stamp, self.parents, self.purge).into_bytes()
    }
}

pub type Vector = BTreeMap<String, u64>;
/// 现存修订的序号，按设备分组
pub type Held = BTreeMap<String, Vec<u64>>;
/// 发给对方的一份快照：对方没见过的修订、版本向量、自己还持有哪些
#[derive(Serialize, Deserialize)]
pub struct Delta {
    pub revs: Vec<Rev>,
    pub vector: Vector,
    pub held: Held,
}
pub type Envelopes = BTreeMap<String, Envelope>;

#[derive(Serialize, Deserialize, Clone)]
pub struct Blob {
    pub id: String,
    pub item: String,
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
}

pub struct Head {
    pub item: Item,
    /// 全部叶子修订；多于一个就是冲突
    pub leaves: Vec<String>,
    pub conflict: bool,
}

/// 锁定时抹掉缓存的明文
impl Drop for Head {
    fn drop(&mut self) {
        self.item.wipe();
    }
}

pub struct Store {
    pub db: Connection,
    pub vault_id: String,
}

pub fn stamp(wall: u64, ctr: u32, device: &str) -> String {
    format!("{wall:012x}-{ctr:06x}-{device}")
}
fn stamp_parts(s: &str) -> Option<(u64, u32)> {
    let mut p = s.splitn(3, '-');
    let (w, c, d) = (p.next()?, p.next()?, p.next()?);
    let v = (u64::from_str_radix(w, 16).ok()?, u32::from_str_radix(c, 16).ok()?);
    // 只认规范写法，这样按字符串排序才等于按时钟排序
    (!d.is_empty() && v.0 <= merge::MAX_WALL && v.1 <= merge::MAX_CTR && stamp(v.0, v.1, d) == s).then_some(v)
}

impl Store {
    pub fn exists(dir: &Path) -> bool {
        dir.join(DB_FILE).exists()
    }
    fn connect(path: &Path) -> Result<Connection> {
        let db = Connection::open(path)?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        // 主程序和自动填充扩展会同时打开；回滚日志模式不会在挂起时长期持锁
        db.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL; PRAGMA secure_delete=ON;")?;
        Ok(db)
    }
    pub fn create(dir: &Path, vault_id: &str) -> Result<Self> {
        let path = dir.join(DB_FILE);
        if path.exists() {
            return err("exists", "本机已经有保险库");
        }
        let db = Self::connect(&path)?;
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        db.execute_batch(
            "CREATE TABLE meta(k TEXT PRIMARY KEY, v BLOB NOT NULL);
             CREATE TABLE revs(id TEXT PRIMARY KEY, item TEXT NOT NULL, device TEXT NOT NULL, seq INTEGER NOT NULL,
                stamp TEXT NOT NULL, parents TEXT NOT NULL, purge INTEGER NOT NULL, body BLOB NOT NULL, UNIQUE(device, seq));
             CREATE INDEX revs_item ON revs(item, stamp);
             CREATE TABLE vv(device TEXT PRIMARY KEY, seq INTEGER NOT NULL);
             CREATE TABLE blobs(id TEXT PRIMARY KEY, item TEXT NOT NULL, data BLOB NOT NULL);
             PRAGMA user_version=1;",
        )?;
        let s = Store { db, vault_id: vault_id.into() };
        s.set_meta("vault_id", vault_id.as_bytes())?;
        s.set_meta("device_id", uuid::Uuid::new_v4().simple().to_string().as_bytes())?;
        Ok(s)
    }
    pub fn open(dir: &Path) -> Result<Self> {
        let db = Self::connect(&dir.join(DB_FILE))?;
        let v: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if v != 1 {
            return err("version", "保险库来自更新的版本，请先升级程序");
        }
        let mut s = Store { db, vault_id: String::new() };
        s.vault_id = s.meta_str("vault_id")?;
        Ok(s)
    }
    pub fn meta(&self, k: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.db.query_row("SELECT v FROM meta WHERE k=?", [k], |r| r.get(0)).optional()?)
    }
    pub fn meta_str(&self, k: &str) -> Result<String> {
        let b = self.meta(k)?.ok_or_else(|| Error::new("storage", format!("保险库缺少 {k}")))?;
        String::from_utf8(b).map_err(|_| Error::new("storage", "保险库元数据损坏"))
    }
    pub fn set_meta(&self, k: &str, v: &[u8]) -> Result<()> {
        self.db.execute("INSERT INTO meta VALUES(?,?) ON CONFLICT(k) DO UPDATE SET v=excluded.v", params![k, v])?;
        Ok(())
    }
    pub fn del_meta(&self, k: &str) -> Result<()> {
        self.db.execute("DELETE FROM meta WHERE k=?", [k])?;
        Ok(())
    }
    pub fn device_id(&self) -> Result<String> {
        self.meta_str("device_id")
    }
    /// 需在事务内调用。旧设备留在名册里，新设备要重新配对
    pub fn new_identity(&self) -> Result<()> {
        if self.meta("moved")?.is_none() {
            self.set_meta("moved", self.device_id()?.as_bytes())?;
        }
        self.set_meta("rejoin", b"1")?;
        self.set_meta("device_id", uuid::Uuid::new_v4().simple().to_string().as_bytes())
    }
    /// 只要别的进程写过，这个数就会变
    pub fn data_version(&self) -> Result<i64> {
        Ok(self.db.query_row("PRAGMA data_version", [], |r| r.get(0))?)
    }

    pub fn tx<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        self.db.execute_batch("BEGIN IMMEDIATE")?;
        match f() {
            Ok(v) => {
                self.db.execute_batch("COMMIT")?;
                Ok(v)
            }
            Err(e) => {
                let _ = self.db.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    pub fn envelopes(&self) -> Result<Envelopes> {
        Ok(match self.meta("envelopes")? {
            Some(b) => serde_json::from_slice(&b)?,
            None => Envelopes::new(),
        })
    }
    pub fn put_envelope(&self, e: Envelope) -> Result<()> {
        let mut all = self.envelopes()?;
        all.insert(e.kind.clone(), e);
        self.set_meta("envelopes", &serde_json::to_vec(&all)?)
    }
    /// 需在事务内调用
    pub fn merge_envelopes(&self, other: &Envelopes) -> Result<bool> {
        let mut all = self.envelopes()?;
        let mut changed = false;
        let mut newest: Option<&str> = None;
        for (k, e) in other {
            if (k == "password" || k == "recovery") && e.kind == *k && stamp_parts(&e.stamp).is_some() && all.get(k).map_or(true, |mine| mine.stamp < e.stamp) {
                all.insert(k.clone(), e.clone());
                newest = newest.max(Some(&e.stamp));
                changed = true;
            }
        }
        if changed {
            self.set_meta("envelopes", &serde_json::to_vec(&all)?)?;
            // 时钟要追上它，否则之后在本机改的主密码会被当成更旧的
            self.tick(newest)?;
        }
        Ok(changed)
    }

    /// 前进时钟：总是比见过的任何修订都新
    pub fn tick(&self, observed: Option<&str>) -> Result<String> {
        let last = self.meta("clock")?.and_then(|b| String::from_utf8(b).ok());
        let last = last.as_deref().and_then(stamp_parts).unwrap_or((0, 0));
        let seen = observed.and_then(stamp_parts).unwrap_or((0, 0));
        let (w, c) = merge::next_clock(last, seen, now_ms()).ok_or_else(|| Error::new("storage", "时钟已到上限"))?;
        let s = stamp(w, c, &self.device_id()?);
        self.set_meta("clock", s.as_bytes())?;
        Ok(s)
    }

    fn row(r: &rusqlite::Row) -> rusqlite::Result<Rev> {
        Ok(Rev {
            id: r.get(0)?, item: r.get(1)?, device: r.get(2)?, seq: r.get::<_, i64>(3)? as u64,
            stamp: r.get(4)?, parents: r.get(5)?, purge: r.get(6)?, body: r.get(7)?,
        })
    }
    fn query(&self, tail: &str, p: impl rusqlite::Params) -> Result<Vec<Rev>> {
        let mut st = self.db.prepare(&format!("SELECT id,item,device,seq,stamp,parents,purge,body FROM revs {tail}"))?;
        let v = st.query_map(p, Self::row)?.collect::<std::result::Result<_, _>>()?;
        Ok(v)
    }
    pub fn revisions(&self, item: &str) -> Result<Vec<Rev>> {
        self.query("WHERE item=? ORDER BY stamp DESC", [item])
    }
    pub fn all_revisions(&self) -> Result<Vec<Rev>> {
        self.query("ORDER BY device, seq", [])
    }
    pub fn vector(&self) -> Result<Vector> {
        let mut st = self.db.prepare("SELECT device,seq FROM vv")?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))?.collect::<std::result::Result<_, _>>()?;
        Ok(v)
    }
    fn bump(&self, device: &str, seq: u64) -> Result<()> {
        self.db.execute("INSERT INTO vv VALUES(?,?) ON CONFLICT(device) DO UPDATE SET seq=max(seq,excluded.seq)", params![device, seq as i64])?;
        Ok(())
    }
    /// 给对方的快照（需在事务内调用）：三部分必须出自同一时刻，
    /// 否则向量可能盖过没发出去的修订，对方就永远收不到它
    pub fn delta(&self, theirs: &Vector) -> Result<Delta> {
        let mut held = Held::new();
        let mut st = self.db.prepare("SELECT device,seq FROM revs ORDER BY device,seq")?;
        for r in st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? as u64)))? {
            let (d, s) = r?;
            held.entry(d).or_default().push(s);
        }
        Ok(Delta { revs: self.missing_from(theirs)?, vector: self.vector()?, held })
    }
    fn missing_from(&self, theirs: &Vector) -> Result<Vec<Rev>> {
        let mut out = vec![];
        for (d, s) in self.vector()? {
            let known = theirs.get(&d).copied().unwrap_or(0);
            if s > known {
                out.extend(self.query("WHERE device=? AND seq>? ORDER BY seq", params![d, known as i64])?);
            }
        }
        Ok(out)
    }

    pub fn decrypt(&self, key: &Key, r: &Rev) -> Result<Option<Item>> {
        let plain = open(key, &r.aad(&self.vault_id), &r.body)?;
        if r.purge {
            return Ok(None);
        }
        let mut item: Item = serde_json::from_slice(&plain)?;
        item.id = r.item.clone();
        Ok(Some(item))
    }

    /// 写入一条本机修订（需在事务内调用）。`base` 是写入者看过的叶子，只有它们算被取代；
    /// 期间别处新来的修改会成为冲突，而不是被悄悄盖掉。None 表示取代全部
    pub fn append(&self, key: &Key, item_id: &str, item: Option<&Item>, base: Option<&[String]>) -> Result<Rev> {
        let device = self.device_id()?;
        let seq = self.vector()?.get(&device).copied().unwrap_or(0) + 1;
        let revs = self.revisions(item_id)?;
        let tips = leaves(&revs);
        let parents = match base {
            None => tips,
            // 本机自己写的总算看过
            Some(b) => revs.iter().filter(|r| b.contains(&r.id) || (r.device == device && tips.contains(&r.id))).map(|r| r.id.clone()).collect(),
        }.join(",");
        let mut r = Rev {
            id: uuid::Uuid::new_v4().simple().to_string(), item: item_id.into(), device: device.clone(), seq,
            stamp: self.tick(None)?, parents, purge: item.is_none(), body: vec![],
        };
        let plain = zeroize::Zeroizing::new(match item { Some(i) => serde_json::to_vec(i)?, None => vec![] });
        r.body = seal(key, &r.aad(&self.vault_id), &plain);
        self.insert(&r)?;
        self.bump(&device, seq)?;
        self.compact(item_id)?;
        Ok(r)
    }
    fn insert(&self, r: &Rev) -> Result<()> {
        self.db.execute(
            "INSERT INTO revs VALUES(?,?,?,?,?,?,?,?)",
            params![r.id, r.item, r.device, r.seq as i64, r.stamp, r.parents, r.purge, r.body],
        )?;
        Ok(())
    }

    /// 合并对方的快照（需在事务内调用）。全部验证通过才写入，返回新收到的条数
    pub fn merge(&self, key: &Key, d: &Delta) -> Result<usize> {
        let mine = self.vector()?;
        let holds = |dev: &str, seq: u64| d.held.get(dev).is_some_and(|v| v.binary_search(&seq).is_ok());
        for r in &d.revs {
            let known = d.vector.get(&r.device).copied().unwrap_or(0);
            if stamp_parts(&r.stamp).is_none() || !r.stamp.ends_with(&format!("-{}", r.device)) || r.seq == 0 || r.seq > known || !holds(&r.device, r.seq) {
                return err("format", "收到的修订不完整");
            }
            self.decrypt(key, r)?;
        }
        let mut touched = std::collections::BTreeSet::new();
        // 对方见过却已不再持有的，本机也清掉
        let mut st = self.db.prepare("SELECT id,item,device,seq FROM revs")?;
        let old = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, i64>(3)? as u64)))?.collect::<std::result::Result<Vec<(String, String, String, u64)>, _>>()?;
        for (id, item, dev, seq) in old {
            if !merge::survives(seq, d.vector.get(&dev).copied().unwrap_or(0), holds(&dev, seq)) {
                self.db.execute("DELETE FROM revs WHERE id=?", [&id])?;
                touched.insert(item);
            }
        }
        let mut n = 0;
        let mut newest: Option<&str> = None;
        for r in d.revs.iter().filter(|r| merge::accept(r.seq, mine.get(&r.device).copied().unwrap_or(0))) {
            self.insert(r)?;
            newest = newest.max(Some(&r.stamp));
            touched.insert(r.item.clone());
            n += 1;
        }
        for (d, s) in &d.vector {
            self.bump(d, *s)?;
        }
        if newest.is_some() {
            self.tick(newest)?;
        }
        for t in touched {
            self.compact(&t)?;
        }
        Ok(n)
    }

    /// 彻底删除标记之前的修订全部抹掉；历史只留最近若干条，但冲突的叶子永远保留
    fn compact(&self, item: &str) -> Result<()> {
        let revs = self.revisions(item)?;
        for (r, keep) in revs.iter().zip(merge::plan(&nodes(&revs))) {
            if !keep {
                self.db.execute("DELETE FROM revs WHERE id=?", [&r.id])?;
            }
        }
        if revs.first().is_some_and(|r| r.purge) {
            self.db.execute("DELETE FROM blobs WHERE item=?", [item])?;
        }
        Ok(())
    }

    pub fn heads(&self, key: &Key) -> Result<BTreeMap<String, Head>> {
        let mut by_item: BTreeMap<String, Vec<Rev>> = BTreeMap::new();
        for r in self.query("ORDER BY stamp DESC", [])? {
            by_item.entry(r.item.clone()).or_default().push(r);
        }
        let mut out = BTreeMap::new();
        for (id, revs) in by_item {
            if let Some(item) = self.decrypt(key, &revs[0])? {
                let leaves = leaves(&revs);
                out.insert(id, Head { conflict: !item.hidden() && leaves.len() > 1, item, leaves });
            }
        }
        Ok(out)
    }

    // ---- 附件 ----
    fn blob_aad(&self, id: &str, item: &str) -> Vec<u8> {
        format!("keys/blob/1|{}|{id}|{item}", self.vault_id).into_bytes()
    }
    pub fn blob_put(&self, key: &Key, item: &str, data: &[u8]) -> Result<String> {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let ct = seal(key, &self.blob_aad(&id, item), data);
        self.db.execute("INSERT INTO blobs VALUES(?,?,?)", params![id, item, ct])?;
        Ok(id)
    }
    pub fn blob_get(&self, key: &Key, id: &str) -> Result<Vec<u8>> {
        let b = self.blob_raw(id)?.ok_or_else(|| Error::new("not_found", "附件还没有同步到这台设备"))?;
        Ok(open(key, &self.blob_aad(&b.id, &b.item), &b.data)?.to_vec())
    }
    pub fn blob_raw(&self, id: &str) -> Result<Option<Blob>> {
        Ok(self.db.query_row("SELECT id,item,data FROM blobs WHERE id=?", [id], |r| Ok(Blob { id: r.get(0)?, item: r.get(1)?, data: r.get(2)? })).optional()?)
    }
    pub fn blob_ids(&self) -> Result<Vec<String>> {
        let mut st = self.db.prepare("SELECT id FROM blobs")?;
        let v = st.query_map([], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
        Ok(v)
    }
    pub fn blob_import(&self, key: &Key, b: &Blob) -> Result<()> {
        open(key, &self.blob_aad(&b.id, &b.item), &b.data)?;
        // 条目已被彻底删除的附件不再收
        let live: bool = self.db.query_row("SELECT EXISTS(SELECT 1 FROM revs WHERE item=? AND purge=0)", [&b.item], |r| r.get(0))?;
        if live {
            self.db.execute("INSERT OR IGNORE INTO blobs VALUES(?,?,?)", params![b.id, b.item, b.data])?;
        }
        Ok(())
    }
}

/// 换成 merge.rs 用的编号；已不在本机的父修订对结果没有影响，直接略过
fn nodes(revs: &[Rev]) -> Vec<merge::Node> {
    let ids: HashMap<&str, u32> = revs.iter().zip(0..).map(|(r, i)| (r.id.as_str(), i)).collect();
    revs.iter().zip(0..).map(|(r, id)| merge::Node { id, parents: r.parents.split(',').filter_map(|p| ids.get(p).copied()).collect(), purge: r.purge }).collect()
}
pub fn leaves(revs: &[Rev]) -> Vec<String> {
    let n = nodes(revs);
    (0..n.len()).filter(|i| merge::is_leaf(&n, *i)).map(|i| revs[i].id.clone()).collect()
}

/// 把真实的 SQLite 存储与证明里的模型逐步对照：随机写入、彻底删除、乱序和重复送达、时钟不准
#[cfg(test)]
mod tests {
    use super::*;
    use rand::{rngs::StdRng, Rng, SeedableRng};
    use std::collections::BTreeSet;

    struct Tmp(std::path::PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    fn check(s: &Store, log: &[Rev]) {
        let v = s.vector().unwrap();
        let seen: Vec<&Rev> = log.iter().filter(|r| r.seq <= v.get(&r.device).copied().unwrap_or(0)).collect();
        for item in ["a", "b"] {
            let seen: Vec<&&Rev> = seen.iter().filter(|r| r.item == item).collect();
            let have = s.revisions(item).unwrap();
            // 定理 3：当前内容是见过的里面最新的
            assert_eq!(have.first().map(|r| &r.id), seen.iter().max_by(|a, b| a.stamp.cmp(&b.stamp)).map(|r| &r.id));
            // 定理 2：叶子只取决于见过什么
            let cut = seen.iter().filter(|r| r.purge).map(|r| &r.stamp).max();
            let want: BTreeSet<String> = seen.iter()
                .filter(|r| cut.map_or(true, |c| r.stamp >= *c) && !seen.iter().any(|c| c.parents.split(',').any(|p| p == r.id)))
                .map(|r| r.id.clone()).collect();
            assert_eq!(leaves(&have).into_iter().collect::<BTreeSet<_>>(), want);
            // 定理 7：比删除标记旧的不会再出现
            assert!(have.iter().all(|r| cut.map_or(true, |c| r.stamp >= *c)));
        }
    }

    #[test]
    fn store_follows_the_proved_model() {
        let key = Key::random();
        for seed in 0..40 {
            let mut g = StdRng::seed_from_u64(seed);
            let dirs: Vec<Tmp> = (0..4).map(|_| Tmp(std::env::temp_dir().join(format!("keys-merge-{}", uuid::Uuid::new_v4().simple())))).collect();
            let st: Vec<Store> = dirs.iter().map(|d| {
                std::fs::create_dir_all(&d.0).unwrap();
                let s = Store::create(&d.0, "v").unwrap();
                s.db.execute_batch("PRAGMA synchronous=OFF").unwrap();
                let skew = g.gen_range(0..7_200_000u64);
                s.set_meta("clock", stamp(now_ms() + skew, g.gen_range(0..3), &s.device_id().unwrap()).as_bytes()).unwrap();
                s
            }).collect();
            let mut log: Vec<Rev> = vec![];
            // 收件人、它报出的向量所对应的快照；可以过期、重复、乱序
            let mut mail: Vec<(usize, Delta)> = vec![];
            for _ in 0..160 {
                let i = g.gen_range(0..4);
                let s = &st[i];
                match g.gen_range(0..10) {
                    0..=4 => {
                        let item = if g.gen_bool(0.8) { "a" } else { "b" };
                        let purge = g.gen_bool(0.03);
                        let blank = Item::default();
                        let tips = leaves(&s.revisions(item).unwrap());
                        let base: Vec<String> = tips.into_iter().filter(|_| g.gen_bool(0.7)).collect();
                        for _ in 0..if g.gen_bool(0.1) { 25 } else { 1 } {
                            let r = s.tx(|| s.append(&key, item, if purge { None } else { Some(&blank) }, if purge { None } else { Some(&base) })).unwrap();
                            log.push(r);
                        }
                    }
                    5..=6 => {
                        let j = g.gen_range(0..4);
                        mail.push((j, s.tx(|| s.delta(&st[j].vector()?)).unwrap()));
                    }
                    _ if !mail.is_empty() => {
                        let k = g.gen_range(0..mail.len());
                        let (j, d) = &mail[k];
                        st[*j].tx(|| st[*j].merge(&key, d)).unwrap();
                        check(&st[*j], &log);
                    }
                    _ => {}
                }
                check(s, &log);
            }
            // 定理 5：互换一次，连历史都相同
            let all = |s: &Store| s.all_revisions().unwrap().into_iter().map(|r| r.id).collect::<Vec<_>>();
            let (x, y) = (st[0].delta(&st[1].vector().unwrap()).unwrap(), st[1].delta(&st[0].vector().unwrap()).unwrap());
            st[0].tx(|| st[0].merge(&key, &y)).unwrap();
            st[1].tx(|| st[1].merge(&key, &x)).unwrap();
            assert_eq!(all(&st[0]), all(&st[1]));
            assert_eq!(st[0].vector().unwrap(), st[1].vector().unwrap());
        }
    }

    #[test]
    fn stamps_sort_like_clocks() {
        let mut g = StdRng::seed_from_u64(1);
        let mut v: Vec<(u64, u32, String)> = (0..2000).map(|_| (g.gen::<u64>() >> g.gen_range(16..64), g.gen::<u32>() >> g.gen_range(8..32), format!("{:032x}", g.gen::<u128>()))).collect();
        v.sort();
        let s: Vec<String> = v.iter().map(|(w, c, d)| stamp(*w, *c, d)).collect();
        assert!(s.windows(2).all(|w| w[0] <= w[1]));
        assert!(v.iter().zip(&s).all(|((w, c, _), s)| stamp_parts(s) == Some((*w, *c))));
        for bad in ["", "+0000000000f-000000-a", "00000000000F-000000-a", "00000000000f-1000000-a", "00000000000f-000000-", "é00000000000-000000-a"] {
            assert_eq!(stamp_parts(bad), None, "{bad}");
        }
    }
}
