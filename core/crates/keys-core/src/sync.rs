//! 局域网去中心化同步。这里只有协议状态机，不碰网络：字节从哪来、发到哪去由客户端决定。
//!
//! 全程后量子：密钥交换与设备身份都用 ML-KEM-1024，传输用 AES-256-GCM，没有椭圆曲线。
//!
//! 配对（新设备加入）
//!   Noise_pqNNpsk2：双方先用一次性 ML-KEM 密钥协商，再混入由 12 位配对码（60 位随机）
//!   经 Argon2id 拉伸得到的 PSK。
//!   - 旁听者破不开 ML-KEM，录下的流量里没有任何能拿来验证猜测的东西。
//!   - 冒充新设备的人能拿到一段可离线验证的密文，但必须在 3 分钟内猜中 60 位才有用：
//!     交出密钥前会再次确认配对码仍然有效。最多 5 次、只用一次。
//!   - 冒充老设备的人什么也拿不到：新设备验证失败就不再说话。
//!
//! 日常同步
//!   Noise_pqXXpsk0：PSK 由保险库密钥派生，外人在第一条消息就被拒绝，也看不到设备公钥；
//!   设备公钥还必须在名册里且未被移除。随后交换版本向量，各自补发对方缺少的修订与附件。
use crate::{crypto::*, error::*, model::Item, store::*, vault::Core};
use clatter::{bytearray::ByteArray, crypto::{cipher::AesGcm, hash::Sha512, kem::rust_crypto_ml_kem::MlKem1024}, handshakepattern as noise, traits::{Handshaker, Kem}, transportstate::TransportState, KeyPair, PqHandshake};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

type Handshake = PqHandshake<MlKem1024, MlKem1024, AesGcm, Sha512>;
type Channel = TransportState<AesGcm, Sha512>;
type Public = <MlKem1024 as Kem>::PubKey;
type Secret = <MlKem1024 as Kem>::SecretKey;

pub const PUBLIC_LEN: usize = 1568;
const SECRET_LEN: usize = 3168;
const CODE_LEN: usize = 12;
const SALT_LEN: usize = 16;
const CHUNK: usize = 60_000;
const MAX_FRAME: usize = 65_535;
const MAX_MSG: usize = 256 * 1024 * 1024;
const OFFER_TTL_MS: u64 = 180_000;

/// 设备身份密钥对：（公钥，私钥）。FIPS 203 的私钥里自带公钥
pub fn new_static() -> Result<(Vec<u8>, zeroize::Zeroizing<Vec<u8>>)> {
    let k = MlKem1024::genkey().map_err(|_| channel_err())?;
    Ok((k.public.as_slice().to_vec(), zeroize::Zeroizing::new(k.secret.as_slice().to_vec())))
}

pub struct Offer {
    pub code: String,
    pub expires: u64,
    tries: u8,
}

enum Stage {
    /// 新设备：等老设备给出盐，再用配对码算出 PSK
    PairStart(Box<Handshake>, zeroize::Zeroizing<String>),
    Handshake(Box<Handshake>),
    Channel(Box<Channel>),
    Dead,
}

pub struct Session {
    stage: Stage,
    initiator: bool,
    pairing: bool,
    /// 加入时使用：本机名称与平台
    join: Option<(String, String)>,
    /// 老设备一侧：这次会话对应哪个配对码，以及是否已经交出密钥
    offered: Option<String>,
    welcomed: bool,
    rx: Vec<u8>,
    msg: Vec<u8>,
    peer: String,
    received: usize,
    sent_end: bool,
    got_end: bool,
}

#[derive(Serialize, Deserialize)]
enum Msg {
    Join { device: String, name: String, platform: String, public: String },
    Welcome { vault_id: String, #[serde(with = "serde_bytes")] vk: Vec<u8>, envelopes: Envelopes },
    State { vector: Vector, envelopes: Envelopes, blobs: Vec<String> },
    Delta(Delta),
    Blob(Blob),
    End,
}

#[derive(Serialize, Default)]
pub struct Step {
    /// base64，需要发给对方的字节
    pub send: String,
    pub done: bool,
    pub joined: bool,
    pub received: usize,
    pub peer: String,
}

fn frame(out: &mut Vec<u8>, body: &[u8]) {
    out.extend((body.len() as u32).to_be_bytes());
    out.extend(body);
}
fn untrusted() -> Error {
    Error::new("untrusted", "对方不属于这个保险库")
}
fn channel_err() -> Error {
    Error::new("channel", "对方没有按协议通信")
}

impl Session {
    fn new(initiator: bool, stage: Stage) -> Self {
        Session { stage, initiator, pairing: false, join: None, offered: None, welcomed: false, rx: vec![], msg: vec![], peer: String::new(), received: 0, sent_end: false, got_end: false }
    }
    fn send(&mut self, out: &mut Vec<u8>, m: &Msg) -> Result<()> {
        let mut plain = zeroize::Zeroizing::new(vec![]);
        ciborium::into_writer(m, &mut *plain)?;
        let Stage::Channel(t) = &mut self.stage else { return Err(channel_err()) };
        let n = plain.chunks(CHUNK).count();
        let mut buf = vec![0u8; MAX_FRAME];
        for (i, c) in plain.chunks(CHUNK).enumerate() {
            let part = zeroize::Zeroizing::new([&[(i + 1 < n) as u8], c].concat());
            let l = t.send(&part, &mut buf)?;
            frame(out, &buf[..l]);
        }
        Ok(())
    }
}

impl Core {
    pub fn pair_begin(&mut self) -> Result<Value> {
        self.unlocked()?;
        let o = Offer { code: human_code(CODE_LEN), expires: now_ms() + OFFER_TTL_MS, tries: 5 };
        let v = json!({"code": o.code, "expires": o.expires, "uri": format!("keys://pair?code={}", o.code)});
        self.offer = Some(o);
        Ok(v)
    }

    fn psk(&self) -> Result<[u8; 32]> {
        Ok(*self.unlocked()?.keys.vk.derive("sync-psk").bytes())
    }
    fn sync_handshake(&self, initiator: bool) -> Result<Box<Handshake>> {
        let (key, psk) = (self.static_private()?, self.psk()?);
        if key.len() != SECRET_LEN {
            return err("storage", "设备密钥已损坏");
        }
        // dk = dk_pke ‖ ek ‖ H(ek) ‖ z
        let pair = KeyPair { public: Public::from_slice(&key[1536..1536 + PUBLIC_LEN]), secret: Secret::from_slice(&key) };
        let mut h = Handshake::new(noise::noise_pqxx().add_psks(&[0], "pqXXpsk0"), b"keys/sync/3", initiator, Some(pair), None, None, None)?;
        h.push_psk(&psk);
        Ok(Box::new(h))
    }
    fn pair_handshake(initiator: bool) -> Result<Box<Handshake>> {
        Ok(Box::new(Handshake::new(noise::noise_pqnn_psk2(), b"keys/pair/3", initiator, None, None, None, None)?))
    }
    fn offer_valid(&self, code: &Option<String>) -> bool {
        self.offer.as_ref().is_some_and(|o| o.expires > now_ms() && Some(&o.code) == code.as_ref())
    }
    fn add_session(&mut self, s: Session) -> u64 {
        let id = self.next_session;
        self.next_session += 1;
        self.sessions.insert(id, s);
        id
    }

    /// 主动发起；返回会话号与首批要发送的字节
    pub fn session_dial(&mut self, join: Option<(&str, &str, &str)>) -> Result<(u64, Step)> {
        let mut out = vec![];
        let mut s;
        if let Some((code, name, platform)) = join {
            let code = normalize_code(code);
            if code.len() != CODE_LEN {
                return err("pair_code", "配对码是 12 位字母或数字");
            }
            let mut h = Self::pair_handshake(true)?;
            let mut buf = vec![0u8; MAX_FRAME];
            let n = h.write_message(&[], &mut buf)?;
            frame(&mut out, &[&b"P3"[..], &buf[..n]].concat());
            s = Session::new(true, Stage::PairStart(h, code.into()));
            s.pairing = true;
            s.join = Some((name.into(), platform.into()));
        } else {
            let mut h = self.sync_handshake(true)?;
            let mut buf = vec![0u8; MAX_FRAME];
            let n = h.write_message(&[], &mut buf)?;
            frame(&mut out, &[&b"S3"[..], &buf[..n]].concat());
            s = Session::new(true, Stage::Handshake(h));
        }
        let id = self.add_session(s);
        Ok((id, Step { send: b64(&out), ..Default::default() }))
    }
    pub fn session_accept(&mut self) -> Result<u64> {
        self.unlocked()?;
        Ok(self.add_session(Session::new(false, Stage::Dead)))
    }
    pub fn session_close(&mut self, id: u64) {
        self.sessions.remove(&id);
    }

    pub fn session_feed(&mut self, id: u64, data: &[u8]) -> Result<Step> {
        let mut s = self.sessions.remove(&id).ok_or_else(|| Error::new("channel", "会话已结束"))?;
        s.rx.extend(data);
        let mut out = vec![];
        let mut joined = false;
        while s.rx.len() >= 4 {
            let len = u32::from_be_bytes(s.rx[..4].try_into().unwrap()) as usize;
            if len > MAX_FRAME {
                return Err(channel_err());
            }
            if s.rx.len() < 4 + len {
                break;
            }
            let body: Vec<u8> = s.rx.drain(..4 + len).skip(4).collect();
            joined |= self.on_frame(&mut s, &body, &mut out)?;
        }
        let step = Step { send: b64(&out), done: s.sent_end && s.got_end, joined, received: s.received, peer: s.peer.clone() };
        if !step.done {
            self.sessions.insert(id, s);
        }
        Ok(step)
    }

    fn on_frame(&mut self, s: &mut Session, body: &[u8], out: &mut Vec<u8>) -> Result<bool> {
        let mut buf = vec![0u8; MAX_FRAME];
        match std::mem::replace(&mut s.stage, Stage::Dead) {
            // 被动方的第一帧决定模式
            Stage::Dead if !s.initiator && s.peer.is_empty() && body.len() > 2 => match &body[..2] {
                b"P3" => {
                    let now = now_ms();
                    let offer = self.offer.as_mut().filter(|o| o.expires > now && o.tries > 0)
                        .ok_or_else(|| Error::new("pair_expired", "配对码已失效，请重新生成"))?;
                    // 先扣次数再回应：中途断线也算一次尝试
                    offer.tries -= 1;
                    s.offered = Some(offer.code.clone());
                    let salt: [u8; SALT_LEN] = random();
                    let psk = stretch(&normalize_code(&offer.code), &salt)?;
                    let mut h = Self::pair_handshake(false)?;
                    h.push_psk(psk.bytes());
                    h.read_message(&body[2..], &mut buf).map_err(|_| channel_err())?;
                    let n = h.write_message(&[], &mut buf)?;
                    frame(out, &[&salt[..], &buf[..n]].concat());
                    s.pairing = true;
                    s.stage = Stage::Channel(Box::new(h.finalize()?));
                }
                b"S3" => {
                    let mut h = self.sync_handshake(false)?;
                    h.read_message(&body[2..], &mut buf).map_err(|_| untrusted())?;
                    let n = h.write_message(&[], &mut buf)?;
                    frame(out, &buf[..n]);
                    s.stage = Stage::Handshake(h);
                }
                b"P2" | b"S2" => return err("version", "对方的 Keys 版本太旧，请先更新"),
                _ => return Err(channel_err()),
            },
            Stage::PairStart(mut h, code) => {
                if body.len() <= SALT_LEN {
                    return Err(channel_err());
                }
                h.push_psk(stretch(&code, &body[..SALT_LEN])?.bytes());
                h.read_message(&body[SALT_LEN..], &mut buf).map_err(|_| Error::new("pair_code", "配对码不正确"))?;
                s.stage = Stage::Channel(Box::new(h.finalize()?));
                let (name, platform) = s.join.clone().ok_or_else(channel_err)?;
                // 新设备此刻还没有保险库，先占位，加入后再正式登记
                s.send(out, &Msg::Join { device: String::new(), name, platform, public: String::new() })?;
            }
            Stage::Handshake(mut h) => {
                h.read_message(body, &mut buf).map_err(|_| untrusted())?;
                if !h.is_finished() {
                    let n = h.write_message(&[], &mut buf)?;
                    frame(out, &buf[..n]);
                }
                if !h.is_finished() {
                    s.stage = Stage::Handshake(h);
                    return Ok(false);
                }
                let remote = h.get_remote_static().map(|k| b64(k.as_slice()));
                s.stage = Stage::Channel(Box::new(h.finalize()?));
                self.refresh(false)?;
                let dev = self.items()?
                    .find(|i| i.kind == "_device" && i.data["pub"].as_str() == remote.as_deref() && remote.is_some())
                    .ok_or_else(|| Error::new("untrusted", "对方设备不在名册中，请重新配对"))?;
                if dev.data["revoked"] == true {
                    return err("revoked", "对方设备已被移除");
                }
                s.peer = if dev.title.is_empty() { "未命名设备".into() } else { dev.title.clone() };
                self.send_state(s, out)?;
            }
            Stage::Channel(mut t) => {
                let n = t.receive(body, &mut buf)?;
                s.stage = Stage::Channel(t);
                if n == 0 || s.msg.len() + n > MAX_MSG {
                    return Err(channel_err());
                }
                s.msg.extend(&buf[1..n]);
                let more = buf[0] == 1;
                zeroize::Zeroize::zeroize(&mut buf);
                if !more {
                    let raw = zeroize::Zeroizing::new(std::mem::take(&mut s.msg));
                    return self.on_msg(s, ciborium::from_reader(&raw[..])?, out);
                }
            }
            Stage::Dead => return Err(channel_err()),
        }
        Ok(false)
    }

    fn send_state(&self, s: &mut Session, out: &mut Vec<u8>) -> Result<()> {
        self.mark()?;
        let st = self.store()?;
        s.send(out, &Msg::State { vector: st.vector()?, envelopes: st.envelopes()?, blobs: st.blob_ids()? })
    }

    fn on_msg(&mut self, s: &mut Session, m: Msg, out: &mut Vec<u8>) -> Result<bool> {
        match m {
            Msg::Join { name, platform, public, device } if s.pairing && !s.initiator => {
                if public.is_empty() {
                    // 第一次：配对码已验证。必须仍在有效期内，否则事后离线算出的码也能用；随即作废，然后交出保险库密钥
                    if !self.offer_valid(&s.offered) {
                        return err("pair_expired", "配对码已失效，请重新生成");
                    }
                    self.offer = None;
                    s.welcomed = true;
                    let st = self.store()?;
                    let w = Msg::Welcome { vault_id: st.vault_id.clone(), vk: self.unlocked()?.keys.vk.bytes().to_vec(), envelopes: st.envelopes()? };
                    s.send(out, &w)?;
                } else if s.welcomed {
                    // 第二次：新设备带着正式公钥登记
                    if unb64(&public)?.len() != PUBLIC_LEN || device.len() != 32 || !device.chars().all(|c| c.is_ascii_hexdigit()) {
                        return Err(channel_err());
                    }
                    s.peer = if name.trim().is_empty() { "未命名设备".into() } else { name.chars().take(60).collect() };
                    let mut d = Item::default();
                    d.id = device;
                    d.kind = "_device".into();
                    d.title = s.peer.clone();
                    d.data = json!({ "pub": public, "platform": platform });
                    self.save(d)?;
                    self.send_state(s, out)?;
                    return Ok(true);
                } else {
                    return Err(channel_err());
                }
            }
            Msg::Welcome { vault_id, vk, envelopes } if s.pairing && s.initiator && s.peer.is_empty() => {
                let vk = Key::from_slice(&zeroize::Zeroizing::new(vk))?;
                let (name, platform) = s.join.clone().ok_or_else(channel_err)?;
                match &self.store {
                    None => {
                        let st = Store::create(&self.dir, &vault_id)?;
                        st.tx(|| st.merge_envelopes(&envelopes))?;
                        self.store = Some(st);
                        self.enter(vk)?;
                    }
                    // 已有同一个保险库（例如从备份恢复）：重新登记即可
                    Some(st) if st.vault_id == vault_id => self.enter(vk)?,
                    Some(_) => return err("exists", "这台设备已有另一个保险库，无法加入"),
                }
                self.register_device(&name, &platform)?;
                s.peer = "已配对设备".into();
                let me = self.store()?.device_id()?;
                let public = self.get(&me)?.data["pub"].as_str().unwrap_or_default().to_string();
                s.send(out, &Msg::Join { device: me, name, platform, public })?;
                self.send_state(s, out)?;
                return Ok(true);
            }
            Msg::State { vector, envelopes, blobs } if !s.peer.is_empty() && !s.sent_end => {
                let st = self.store()?;
                let me = st.device_id()?;
                if vector.get(&me).copied().unwrap_or(0) > st.vector()?.get(&me).copied().unwrap_or(0) {
                    self.rolled_back()?;
                    return err("rejoin", "这台设备的数据是从旧副本还原的，请用配对码重新连接");
                }
                let st = self.store()?;
                st.tx(|| st.merge_envelopes(&envelopes))?;
                self.mark()?; // 上面之后可能又写了新的，发出去之前记下
                s.send(out, &Msg::Delta(st.tx(|| st.delta(&vector))?))?;
                let have: std::collections::HashSet<String> = blobs.into_iter().collect();
                for id in st.blob_ids()?.into_iter().filter(|i| !have.contains(i)) {
                    if let Some(b) = st.blob_raw(&id)? {
                        s.send(out, &Msg::Blob(b))?;
                    }
                }
                s.send(out, &Msg::End)?;
                s.sent_end = true;
            }
            Msg::Delta(d) if !s.peer.is_empty() => {
                let (st, o) = (self.store()?, self.unlocked()?);
                s.received += st.tx(|| st.merge(&o.keys.item, &d))?;
                st.del_meta("rejoin")?;
                self.refresh(true)?;
            }
            Msg::Blob(b) if !s.peer.is_empty() => self.store()?.blob_import(&self.unlocked()?.keys.blob, &b)?,
            Msg::End if !s.peer.is_empty() => s.got_end = true,
            _ => return Err(channel_err()),
        }
        Ok(false)
    }

    // ---- 发现：广播内容每次随机，外人无法据此追踪同一个保险库 ----
    pub fn beacon(&self) -> Result<Value> {
        let n: [u8; 16] = random();
        let k = self.unlocked()?.keys.vk.derive("beacon");
        Ok(json!({"n": b64url(&n), "t": b64url(&mac(&k, &n)[..12])}))
    }
    pub fn beacon_check(&self, n: &str, t: &str) -> Result<bool> {
        let k = self.unlocked()?.keys.vk.derive("beacon");
        Ok(ct_eq(&mac(&k, &unb64url(n)?)[..12], &unb64url(t)?))
    }
}
