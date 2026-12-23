use crate::{crypto::b64, error::*, model::*, vault::Core};
use rsa::{pkcs1::DecodeRsaPrivateKey, pkcs8::DecodePrivateKey};
use ssh_key::{private::{KeypairData, RsaKeypair}, rand_core::OsRng, Algorithm, HashAlg, LineEnding, PrivateKey};

fn to_item(k: &PrivateKey, title: &str) -> Result<Item> {
    let pem = k.to_openssh(LineEnding::LF)?;
    let public = k.public_key().to_openssh()?;
    let kind = match k.algorithm() {
        Algorithm::Rsa { .. } => match k.key_data() {
            KeypairData::Rsa(r) => format!("RSA {}", r.public.n.as_positive_bytes().map_or(0, |b| b.len() * 8)),
            _ => "RSA".into(),
        },
        Algorithm::Ed25519 => "Ed25519".into(),
        a => a.to_string(),
    };
    let mut i = Item::default();
    i.kind = "ssh".into();
    i.title = title.into();
    i.fields = vec![
        Field::new("key_type", "类型", "text", &kind),
        Field::new("fingerprint", "指纹", "text", &k.fingerprint(HashAlg::Sha256).to_string()),
        Field::new("public_key", "公钥", "multiline", &public),
        Field::new("private_key", "私钥", "secret", &pem),
    ];
    Ok(i)
}

pub fn generate(alg: &str, comment: &str) -> Result<Item> {
    let mut k = match alg {
        "rsa" => PrivateKey::new(KeypairData::Rsa(RsaKeypair::random(&mut OsRng, 4096)?), comment)?,
        _ => PrivateKey::random(&mut OsRng, Algorithm::Ed25519)?,
    };
    k.set_comment(comment);
    to_item(&k, if comment.is_empty() { "SSH 密钥" } else { comment })
}

/// RFC 8410：固定的 16 字节开头，后面是 32 字节种子
fn ed25519_pkcs8(pem: &str) -> Option<[u8; 32]> {
    let b: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
    let d = zeroize::Zeroizing::new(crate::crypto::unb64(b.trim()).ok()?);
    const OID: [u8; 9] = [0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22];
    (d.len() >= 48 && d[0] == 0x30 && d[5..14] == OID && d[14..16] == [0x04, 0x20]).then(|| d[16..48].try_into().unwrap())
}

/// 支持 OpenSSH（含口令加密）、PKCS#1 与 PKCS#8 的 RSA、PKCS#8 的 Ed25519
pub fn import(pem: &str, passphrase: &str, title: &str) -> Result<Item> {
    let pem = pem.trim().replace("\r\n", "\n") + "\n";
    let k = if pem.contains("BEGIN OPENSSH PRIVATE KEY") {
        let k = PrivateKey::from_openssh(&pem)?;
        if k.is_encrypted() {
            if passphrase.is_empty() {
                return err("ssh_passphrase", "这个密钥有口令保护，请输入口令");
            }
            k.decrypt(passphrase).map_err(|_| Error::new("ssh_passphrase", "密钥口令不正确"))?
        } else {
            k
        }
    } else if let Some(seed) = ed25519_pkcs8(&pem) {
        PrivateKey::new(KeypairData::Ed25519(ssh_key::private::Ed25519Keypair::from_seed(&seed)), title)?
    } else {
        let r = rsa::RsaPrivateKey::from_pkcs1_pem(&pem).ok().or_else(|| rsa::RsaPrivateKey::from_pkcs8_pem(&pem).ok())
            .ok_or_else(|| Error::new("ssh", "无法识别的私钥格式（支持 OpenSSH 与 RSA PEM）"))?;
        PrivateKey::new(KeypairData::Rsa(RsaKeypair::try_from(r)?), title)?
    };
    let name = if !title.is_empty() { title } else if !k.comment().is_empty() { k.comment() } else { "SSH 密钥" };
    to_item(&k, name)
}

pub struct Identity {
    pub item: String,
    pub title: String,
    pub blob: Vec<u8>,
}

impl Core {
    pub fn ssh_identities(&self) -> Result<Vec<Identity>> {
        Ok(self.items()?.filter(|i| i.kind == "ssh" && i.active())
            .filter_map(|i| {
                let k = ssh_key::PublicKey::from_openssh(i.field("public_key")?).ok()?;
                Some(Identity { item: i.id.clone(), title: i.name(), blob: k.to_bytes().ok()? })
            })
            .collect())
    }
    pub fn ssh_sign(&self, item: &str, data: &[u8], flags: u32) -> Result<Vec<u8>> {
        use rsa::{pkcs1v15, signature::{SignatureEncoding, Signer}};
        let pem = self.get(item)?.field("private_key").ok_or_else(|| Error::new("ssh", "缺少私钥"))?;
        let k = PrivateKey::from_openssh(pem)?;
        let (alg, sig): (String, Vec<u8>) = match k.key_data() {
            KeypairData::Rsa(r) => {
                let key = rsa::RsaPrivateKey::try_from(r)?;
                // 不提供已被淘汰的 SHA-1 签名
                if flags & 4 != 0 {
                    ("rsa-sha2-512".into(), pkcs1v15::SigningKey::<sha2::Sha512>::new(key).sign(data).to_vec())
                } else {
                    ("rsa-sha2-256".into(), pkcs1v15::SigningKey::<sha2::Sha256>::new(key).sign(data).to_vec())
                }
            }
            _ => {
                let s: ssh_key::Signature = k.try_sign(data).map_err(|e| Error::new("ssh", e.to_string()))?;
                (s.algorithm().to_string(), s.as_bytes().to_vec())
            }
        };
        Ok([put(alg.as_bytes()), put(&sig)].concat())
    }
}
pub fn put(b: &[u8]) -> Vec<u8> {
    [&(b.len() as u32).to_be_bytes()[..], b].concat()
}
pub fn fingerprint(blob: &[u8]) -> String {
    format!("SHA256:{}", b64(&crate::crypto::sha256(blob)).trim_end_matches('='))
}
