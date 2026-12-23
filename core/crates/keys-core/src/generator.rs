use crate::error::*;
use rand::{rngs::OsRng, seq::SliceRandom, Rng};
use serde::Deserialize;

#[derive(Deserialize, Clone)]
#[serde(default)]
pub struct Recipe {
    pub mode: String, // random | words | pin
    pub length: usize,
    pub digits: bool,
    pub symbols: bool,
    pub upper: bool,
    pub words: usize,
    pub separator: String,
    pub capitalize: bool,
}
impl Default for Recipe {
    fn default() -> Self {
        Recipe { mode: "random".into(), length: 20, digits: true, symbols: true, upper: true, words: 4, separator: "-".into(), capitalize: false }
    }
}

pub fn generate(r: &Recipe) -> Result<String> {
    let rng = &mut OsRng;
    match r.mode.as_str() {
        "pin" => Ok((0..r.length.clamp(3, 12)).map(|_| char::from(b'0' + rng.gen_range(0..10u8))).collect()),
        "words" => {
            let list = bip39::Language::English.word_list();
            let w: Vec<String> = (0..r.words.clamp(3, 12))
                .map(|_| {
                    let w = list[rng.gen_range(0..list.len())];
                    if r.capitalize { w[..1].to_uppercase() + &w[1..] } else { w.to_string() }
                })
                .collect();
            Ok(w.join(&r.separator))
        }
        _ => {
            // 去掉容易看错的 l I O 0 1
            let mut sets: Vec<&[u8]> = vec![b"abcdefghijkmnopqrstuvwxyz"];
            if r.upper { sets.push(b"ABCDEFGHJKLMNPQRSTUVWXYZ") }
            if r.digits { sets.push(b"23456789") }
            if r.symbols { sets.push(b"!@#$%^&*-_=+?.") }
            let len = r.length.clamp(8, 128);
            let all: Vec<u8> = sets.concat();
            // 整体均匀抽样后拒绝不含某一类的结果，不引入位置偏差
            for _ in 0..10_000 {
                let s: Vec<u8> = (0..len).map(|_| *all.choose(rng).unwrap()).collect();
                if sets.iter().all(|set| s.iter().any(|c| set.contains(c))) {
                    return Ok(String::from_utf8(s).unwrap());
                }
            }
            err("generate", "无法生成满足条件的密码")
        }
    }
}

/// 0–4，外加离线破解时间的估计
pub fn strength(pw: &str) -> (u8, f64) {
    if pw.is_empty() {
        return (0, 0.0);
    }
    let cut: String = pw.chars().take(72).collect();
    let e = zxcvbn::zxcvbn(&cut, &[]);
    (e.score() as u8, e.guesses_log10())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn respects_recipe() {
        for _ in 0..50 {
            let p = generate(&Recipe { length: 12, symbols: false, ..Default::default() }).unwrap();
            assert_eq!(p.len(), 12);
            assert!(p.chars().all(|c| c.is_ascii_alphanumeric()) && p.chars().any(|c| c.is_ascii_digit()));
        }
        assert_eq!(generate(&Recipe { mode: "words".into(), words: 5, ..Default::default() }).unwrap().split('-').count(), 5);
        assert!(generate(&Recipe { mode: "pin".into(), length: 6, ..Default::default() }).unwrap().chars().all(|c| c.is_ascii_digit()));
        assert!(strength("password").0 < 2 && strength("vK8#qLz92!mXw4Rt").0 == 4);
    }
}
