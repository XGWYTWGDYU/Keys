use crate::error::*;
use hmac::{Hmac, Mac};

pub struct Totp {
    secret: Vec<u8>,
    alg: String,
    digits: u32,
    pub period: u64,
}

fn base32(s: &str) -> Option<Vec<u8>> {
    let (mut acc, mut bits, mut out) = (0u32, 0, vec![]);
    for c in s.to_uppercase().chars().filter(|c| !c.is_whitespace() && *c != '-' && *c != '=') {
        let v = "ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".find(c)? as u32;
        acc = ((acc << 5) | v) & 0xfff;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    (!out.is_empty()).then_some(out)
}

impl Totp {
    /// 接受 otpauth:// 链接或裸 Base32
    pub fn parse(s: &str) -> Result<Self> {
        let bad = || Error::new("otp", "验证码密钥格式不正确");
        let mut t = Totp { secret: vec![], alg: "SHA1".into(), digits: 6, period: 30 };
        if s.trim().to_lowercase().starts_with("otpauth://") {
            let u = url::Url::parse(s.trim()).map_err(|_| bad())?;
            if u.host_str() != Some("totp") {
                return err("otp", "只支持基于时间的验证码");
            }
            for (k, v) in u.query_pairs() {
                match k.to_lowercase().as_str() {
                    "secret" => t.secret = base32(&v).ok_or_else(bad)?,
                    "algorithm" => t.alg = v.to_uppercase().replace('-', ""),
                    "digits" => t.digits = v.parse().map_err(|_| bad())?,
                    "period" => t.period = v.parse().map_err(|_| bad())?,
                    _ => {}
                }
            }
        } else {
            t.secret = base32(s).ok_or_else(bad)?;
        }
        if t.secret.is_empty() || !(6..=8).contains(&t.digits) || !(5..=300).contains(&t.period) {
            return Err(bad());
        }
        Ok(t)
    }
    /// 同一个密钥的不同写法得到同一个值
    pub fn identity(&self) -> String {
        format!("{}:{}:{}:{}", self.alg, self.digits, self.period, crate::crypto::b64(&self.secret))
    }
    pub fn at(&self, unix: u64) -> String {
        let msg = (unix / self.period).to_be_bytes();
        macro_rules! h {
            ($d:ty) => {{
                let mut m = <Hmac<$d> as Mac>::new_from_slice(&self.secret).unwrap();
                m.update(&msg);
                m.finalize().into_bytes().to_vec()
            }};
        }
        let d = match self.alg.as_str() {
            "SHA256" => h!(sha2::Sha256),
            "SHA512" => h!(sha2::Sha512),
            _ => h!(sha1::Sha1),
        };
        let o = (d[d.len() - 1] & 15) as usize;
        let n = u32::from_be_bytes([d[o] & 0x7f, d[o + 1], d[o + 2], d[o + 3]]);
        format!("{:0w$}", n % 10u32.pow(self.digits), w = self.digits as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rfc6238() {
        let k = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        let t = Totp::parse(&format!("otpauth://totp/x?secret={k}&digits=8")).unwrap();
        assert_eq!(t.at(59), "94287082");
        assert_eq!(t.at(1111111109), "07081804");
        assert_eq!(t.at(20000000000), "65353130");
        assert_eq!(Totp::parse("gezd gnbv gy3t qojq gezd gnbv gy3t qojq").unwrap().at(59), "287082");
        assert!(Totp::parse("not base32!").is_err());
    }
}
