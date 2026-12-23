//! 密钥层级
//!
//!   保险库密钥 VK（随机 256 位，从不直接落盘）
//!     ├─ 封装 1：主密码 → Argon2id → KEK → 包住 VK
//!     ├─ 封装 2：Secure Enclave ML-KEM-1024 → KEK → 包住 VK（由客户端完成，只在本机有效）
//!     └─ 封装 3：恢复码（可选，160 位随机）→ Argon2id → KEK → 包住 VK
//!
//! 每个封装都能单独打开保险库，任何一个坏掉都不影响其他。
//!
//! 只用两类密码学：256 位对称（AES-256-GCM、HKDF/HMAC-SHA-256、Argon2id）与
//! 后量子密钥封装（ML-KEM-1024）。保险库的机密性不依赖任何椭圆曲线或 RSA。
use crate::error::*;
use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct Key([u8; 32]);

impl Key {
    pub fn random() -> Self {
        Key(random())
    }
    pub fn from_slice(b: &[u8]) -> Result<Self> {
        <[u8; 32]>::try_from(b).map(Key).map_err(|_| Error::new("key", "密钥长度不正确"))
    }
    pub fn bytes(&self) -> &[u8; 32] {
        &self.0
    }
    /// 不同用途使用互相独立的子密钥。
    pub fn derive(&self, purpose: &str) -> Key {
        let mut out = [0u8; 32];
        Hkdf::<Sha256>::new(Some(b"keys/v2"), &self.0)
            .expand(purpose.as_bytes(), &mut out)
            .expect("hkdf length");
        Key(out)
    }
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    OsRng.fill_bytes(&mut b);
    b
}

const SALT: usize = 24;
/// GCM 的 96 位 nonce 随机选取时，同一把密钥用多了会相撞。
/// 所以每条消息先用 192 位随机盐派生一把只用一次的 AES-256 密钥，nonce 固定为零。
fn aes(key: &Key, salt: &[u8]) -> Aes256Gcm {
    let mut k = Zeroizing::new([0u8; 32]);
    Hkdf::<Sha256>::new(Some(salt), key.bytes()).expand(b"keys/aes-256-gcm/2", &mut *k).expect("hkdf length");
    Aes256Gcm::new((&*k).into())
}

/// 输出 = 24 字节随机盐 ‖ AES-256-GCM 密文与标签
pub fn seal(key: &Key, aad: &[u8], plain: &[u8]) -> Vec<u8> {
    let salt: [u8; SALT] = random();
    let ct = aes(key, &salt).encrypt(&Nonce::default(), Payload { msg: plain, aad }).expect("encrypt");
    [&salt[..], &ct].concat()
}

pub fn open(key: &Key, aad: &[u8], sealed: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    if sealed.len() < SALT + 16 {
        return err("decrypt", "密文不完整");
    }
    let (salt, ct) = sealed.split_at(SALT);
    aes(key, salt)
        .decrypt(&Nonce::default(), Payload { msg: ct, aad })
        .map(Zeroizing::new)
        .map_err(|_| Error::new("decrypt", "解密失败，数据可能被改动过"))
}

pub fn mac(key: &Key, data: &[u8]) -> [u8; 32] {
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(key.bytes()).expect("hmac");
    m.update(data);
    m.finalize().into_bytes().into()
}
pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    subtle::ConstantTimeEq::ct_eq(a, b).into()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Kdf {
    pub alg: String,
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
    pub salt: String,
}

impl Kdf {
    pub fn fresh() -> Self {
        // 64 MiB：iOS 自动填充扩展的内存上限约 120 MiB，再高会被系统杀掉。
        Kdf { alg: "argon2id".into(), m_kib: 64 * 1024, t: 3, p: 1, salt: b64(&random::<16>()) }
    }
    fn run(&self, secret: &[u8]) -> Result<Key> {
        if self.alg != "argon2id" || !(8 * 1024..=1024 * 1024).contains(&self.m_kib) || !(1..=20).contains(&self.t) || !(1..=8).contains(&self.p) {
            return err("kdf", "不支持的口令派生参数");
        }
        let params = argon2::Params::new(self.m_kib, self.t, self.p, Some(32)).map_err(|e| Error::new("kdf", e.to_string()))?;
        let mut out = [0u8; 32];
        argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
            .hash_password_into(secret, &unb64(&self.salt)?, &mut out)
            .map_err(|e| Error::new("kdf", e.to_string()))?;
        Ok(Key(out))
    }
}

/// 配对码 → 256 位密钥。盐由出示配对码的一方每次随机给出，无法提前建表
pub fn stretch(code: &str, salt: &[u8]) -> Result<Key> {
    Kdf { salt: b64(salt), ..Kdf::fresh() }.run(code.as_bytes())
}

/// 用口令包住保险库密钥。整个结构可以公开存放。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Envelope {
    pub v: u32,
    pub kind: String,
    pub kdf: Kdf,
    pub ct: String,
    /// 同步时较新的封装胜出
    pub stamp: String,
}

impl Envelope {
    fn aad(vault_id: &str, kind: &str, kdf: &Kdf) -> Vec<u8> {
        format!("keys/envelope/2|{vault_id}|{kind}|{}|{}|{}|{}|{}", kdf.alg, kdf.m_kib, kdf.t, kdf.p, kdf.salt).into_bytes()
    }
    pub fn wrap(vault_id: &str, kind: &str, secret: &str, vk: &Key, stamp: String) -> Result<Self> {
        let kdf = Kdf::fresh();
        let kek = kdf.run(secret.as_bytes())?;
        let ct = b64(&seal(&kek, &Self::aad(vault_id, kind, &kdf), vk.bytes()));
        Ok(Envelope { v: 2, kind: kind.into(), kdf, ct, stamp })
    }
    pub fn unwrap(&self, vault_id: &str, secret: &str) -> Result<Key> {
        if self.v != 2 {
            return err("format", "这是旧加密格式的数据，当前版本无法打开");
        }
        let kek = self.kdf.run(secret.as_bytes())?;
        let raw = open(&kek, &Self::aad(vault_id, &self.kind, &self.kdf), &unb64(&self.ct)?)
            .map_err(|_| Error::new("wrong_password", if self.kind == "recovery" { "恢复码不正确" } else { "主密码不正确" }))?;
        Key::from_slice(&raw)
    }
}

// ---- 编码 ----
use base64::{engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD}, Engine};
pub fn b64(b: &[u8]) -> String {
    STANDARD.encode(b)
}
pub fn unb64(s: &str) -> Result<Vec<u8>> {
    Ok(STANDARD.decode(s.trim())?)
}
pub fn b64url(b: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(b)
}
pub fn unb64url(s: &str) -> Result<Vec<u8>> {
    Ok(URL_SAFE_NO_PAD.decode(s.trim().trim_end_matches('='))?)
}

/// Crockford Base32：没有 I L O U，手抄不易出错。
const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
pub fn human_code(chars: usize) -> String {
    let mut buf = vec![0u8; chars];
    OsRng.fill_bytes(&mut buf);
    let s: Vec<u8> = buf.iter().map(|b| CROCKFORD[(b & 31) as usize]).collect();
    s.chunks(4).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("-")
}
pub fn normalize_code(s: &str) -> String {
    s.to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| match c { 'O' => '0', 'I' | 'L' => '1', c => c })
        .collect()
}
