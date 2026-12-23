//! WebAuthn 认证器："none" 证明，可同步凭据。
//!
//! 算法由网站列出、我们来挑：只要网站接受 ML-DSA（后量子签名）就一定用它，
//! 否则只能用 ES256——这是网站或系统的限制（iOS 目前只向第三方转达 ES256），换不掉。ES256 只保护那一个网站的登录，不参与保险库加密。
use crate::{crypto::*, error::*, model::*, store::now_ms, vault::Core};
use ml_dsa::{MlDsa44, MlDsa65, MlDsa87, MlDsaParams};
use p256::ecdsa::{signature::Signer, Signature, SigningKey};
use p256::pkcs8::EncodePublicKey;
use serde_json::{json, Value};

const AAGUID: [u8; 16] = [0xe9, 0xd4, 0xed, 0xf3, 0x9b, 0x95, 0x4e, 0xe6, 0xbb, 0x56, 0xf4, 0xb7, 0x84, 0x60, 0xbc, 0x3e];
// UP | UV | BE | BS：用户在场、已验证、可备份、已备份
const FLAGS: u8 = 0x01 | 0x04 | 0x08 | 0x10;
const AT: u8 = 0x40;

/// 按偏好排序
const PREFERRED: [i32; 4] = [-49, -50, -48, ES256];
const ES256: i32 = -7;
/// 网站没列就按规范默认（ES256、RS256）
pub fn choose_alg(offered: &[i32]) -> Option<i32> {
    if offered.is_empty() { Some(ES256) } else { PREFERRED.into_iter().find(|a| offered.contains(a)) }
}

struct Signer32 { alg: i32, secret: Key }

fn dsa_public<P: MlDsaParams>(seed: &[u8; 32]) -> Vec<u8> {
    ml_dsa::ExpandedSigningKey::<P>::from_seed(&(*seed).into()).verifying_key().encode().to_vec()
}
fn dsa_sign<P: MlDsaParams>(seed: &[u8; 32], m: &[u8]) -> Result<Vec<u8>> {
    let s = ml_dsa::ExpandedSigningKey::<P>::from_seed(&(*seed).into()).sign_deterministic(m, &[]);
    Ok(s.map_err(|_| Error::new("passkey", "签名失败"))?.encode().to_vec())
}

impl Signer32 {
    fn es256(&self) -> Result<SigningKey> {
        SigningKey::from_slice(self.secret.bytes()).map_err(|_| Error::new("passkey", "通行密钥已损坏"))
    }
    fn generate(alg: i32) -> Self {
        let secret = if alg == ES256 {
            Key::from_slice(&zeroize::Zeroizing::new(SigningKey::random(&mut rand::rngs::OsRng).to_bytes())[..]).expect("32 bytes")
        } else { Key::random() };
        Signer32 { alg, secret }
    }
    /// （COSE_Key，SubjectPublicKeyInfo）
    fn public(&self) -> Result<(Vec<u8>, Vec<u8>)> {
        let seed = self.secret.bytes();
        let (raw, oid, neg) = match self.alg {
            ES256 => {
                let k = self.es256()?;
                let pt = k.verifying_key().to_encoded_point(false);
                // {1:2, 3:-7, -1:1, -2:x, -3:y}
                let cose = [&[0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21, 0x58, 0x20][..], pt.x().unwrap(), &[0x22, 0x58, 0x20], pt.y().unwrap()].concat();
                let spki = k.verifying_key().to_public_key_der().map_err(|e| Error::new("passkey", e.to_string()))?;
                return Ok((cose, spki.as_bytes().to_vec()));
            }
            -48 => (dsa_public::<MlDsa44>(seed), 0x11, 47),
            -49 => (dsa_public::<MlDsa65>(seed), 0x12, 48),
            -50 => (dsa_public::<MlDsa87>(seed), 0x13, 49),
            _ => return err("passkey", "不支持的通行密钥算法"),
        };
        // {1:7 (AKP), 3:alg, -1:pub}
        let n = raw.len() as u16;
        let cose = [&[0xa3, 0x01, 0x07, 0x03, 0x38, neg, 0x20, 0x59][..], &n.to_be_bytes(), &raw].concat();
        // SEQ { SEQ { OID 2.16.840.1.101.3.4.3.x }, BIT STRING { 00 ‖ pub } }
        let spki = [&[0x30, 0x82][..], &(n + 18).to_be_bytes(), &[0x30, 0x0b, 0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x03, oid, 0x03, 0x82],
            &(n + 1).to_be_bytes(), &[0], &raw].concat();
        Ok((cose, spki))
    }
    fn sign(&self, m: &[u8]) -> Result<Vec<u8>> {
        let seed = self.secret.bytes();
        match self.alg {
            ES256 => { let s: Signature = self.es256()?.sign(m); Ok(s.to_der().as_bytes().to_vec()) }
            -48 => dsa_sign::<MlDsa44>(seed, m),
            -49 => dsa_sign::<MlDsa65>(seed, m),
            -50 => dsa_sign::<MlDsa87>(seed, m),
            _ => err("passkey", "不支持的通行密钥算法"),
        }
    }
}

fn auth_data(rp: &str, attested: Option<(&[u8], &[u8])>) -> Vec<u8> {
    let mut d = sha256(rp.as_bytes()).to_vec();
    d.push(FLAGS | if attested.is_some() { AT } else { 0 });
    d.extend([0u8; 4]); // 可同步凭据的计数器恒为 0
    if let Some((id, cose)) = attested {
        d.extend(AAGUID);
        d.extend((id.len() as u16).to_be_bytes());
        d.extend(id);
        d.extend(cose);
    }
    d
}
fn attestation(auth: &[u8]) -> Vec<u8> {
    let mut o = vec![0xa3, 0x63];
    o.extend(b"fmt");
    o.push(0x64);
    o.extend(b"none");
    o.push(0x67);
    o.extend(b"attStmt");
    o.push(0xa0);
    o.push(0x68);
    o.extend(b"authData");
    // CTAP2 规范 CBOR 要求长度用最短编码，WebKit 会拒收多余的字节
    if auth.len() < 256 {
        o.extend([0x58, auth.len() as u8]);
    } else {
        o.push(0x59);
        o.extend((auth.len() as u16).to_be_bytes());
    }
    o.extend(auth);
    o
}

pub struct NewPasskey<'a> {
    pub rp_id: &'a str,
    pub rp_name: &'a str,
    pub user_handle: &'a [u8],
    pub user_name: &'a str,
    pub user_display: &'a str,
    /// 指定则存进已有登录，否则按域名 + 用户名寻找，再不行就新建
    pub item: Option<&'a str>,
    /// 网站接受的 COSE 算法
    pub algs: &'a [i32],
}

impl Core {
    pub fn passkey_create(&mut self, n: NewPasskey) -> Result<Value> {
        if n.rp_id.is_empty() || n.user_handle.is_empty() || n.user_handle.len() > 64 {
            return err("passkey", "网站提供的通行密钥参数不正确");
        }
        let alg = choose_alg(n.algs).ok_or_else(|| Error::new("passkey", "网站不接受 Keys 支持的通行密钥算法"))?;
        let key = Signer32::generate(alg);
        let cred: [u8; 16] = random();
        let pk = Passkey {
            credential_id: b64url(&cred),
            rp_id: n.rp_id.into(),
            rp_name: if n.rp_name.is_empty() { n.rp_id.into() } else { n.rp_name.into() },
            user_handle: b64url(n.user_handle),
            user_name: n.user_name.into(),
            user_display: n.user_display.into(),
            private_key: b64url(key.secret.bytes()),
            alg,
            created: now_ms(),
        };
        let site = format!("https://{}", n.rp_id);
        let target = match n.item {
            Some(id) => Some(id.to_string()),
            None => self.items()?
                .find(|i| i.active() && i.kind == "login" && !n.user_name.is_empty() && i.username().eq_ignore_ascii_case(n.user_name)
                    && i.urls.iter().any(|u| crate::matching::score(u, &site) > 0))
                .map(|i| i.id.clone()),
        };
        let mut item = match target {
            Some(id) => self.get(&id)?.clone(),
            None => {
                let mut i = Item::default();
                i.kind = "login".into();
                i.title = pk.rp_name.clone();
                i.urls = vec![site];
                i.fields = vec![Field::new("username", "用户名", "text", n.user_name), Field::new("password", "密码", "secret", "")];
                i
            }
        };
        // 同一账号重复注册时替换旧的
        item.passkeys.retain(|p| !(p.rp_id == pk.rp_id && p.user_handle == pk.user_handle));
        item.passkeys.push(pk.clone());
        let id = self.save(item)?;
        let (cose, spki) = key.public()?;
        let auth = auth_data(n.rp_id, Some((&cred, &cose)));
        Ok(json!({
            "item": id, "credential_id": pk.credential_id,
            "attestation_object": b64url(&attestation(&auth)),
            "auth_data": b64url(&auth), "public_key": b64url(&spki), "alg": alg,
        }))
    }

    pub fn passkeys_for(&self, rp_id: &str, allowed: &[String]) -> Result<Vec<(String, Passkey)>> {
        Ok(self.items()?.filter(|i| i.active())
            .flat_map(|i| i.passkeys.iter().map(move |p| (i.id.clone(), p.clone())))
            .filter(|(_, p)| p.rp_id == rp_id && (allowed.is_empty() || allowed.contains(&p.credential_id)))
            .collect())
    }

    pub fn passkey_assert(&self, rp_id: &str, credential_id: &str, client_hash: &[u8]) -> Result<Value> {
        if client_hash.len() != 32 {
            return err("passkey", "clientDataHash 长度不正确");
        }
        let (_, p) = self.passkeys_for(rp_id, &[credential_id.to_string()])?.into_iter().next()
            .ok_or_else(|| Error::new("not_found", "找不到对应的通行密钥"))?;
        let key = Signer32 { alg: p.alg, secret: Key::from_slice(&zeroize::Zeroizing::new(unb64url(&p.private_key)?))? };
        let auth = auth_data(rp_id, None);
        let sig = key.sign(&[&auth[..], client_hash].concat())?;
        Ok(json!({
            "credential_id": p.credential_id, "auth_data": b64url(&auth),
            "signature": b64url(&sig), "user_handle": p.user_handle,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn attestation_uses_shortest_lengths() {
        for (n, head) in [(148usize, vec![0x58, 148]), (300, vec![0x59, 1, 44])] {
            let o = attestation(&vec![7; n]);
            let at = o.windows(8).position(|w| w == b"authData").unwrap() + 8;
            assert_eq!(&o[at..at + head.len()], &head[..]);
            assert_eq!(o.len(), at + head.len() + n);
        }
    }
}
