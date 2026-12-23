use crate::{error::*, generator, model::Item, vault::Core};
use serde_json::{json, Map, Value};
use sha1::{Digest, Sha1};
use std::collections::{BTreeSet, HashMap};

pub fn sha1_hex(pw: &str) -> String {
    Sha1::digest(pw.as_bytes()).iter().map(|b| format!("{b:02X}")).collect()
}

/// 解析 "2027-03"、"2027-03-15"、"03/27"、"03/2027"，返回 (年, 月)
fn year_month(s: &str) -> Option<(i32, u32)> {
    let p: Vec<&str> = s.trim().split(['-', '/', '.']).map(str::trim).collect();
    let (y, m) = if p[0].len() == 4 { (p[0], p.get(1)?) } else { (*p.last()?, &p[0]) };
    let y: i32 = y.parse().ok()?;
    let m: u32 = m.parse().ok()?;
    (1..=12).contains(&m).then_some((if y < 100 { y + 2000 } else { y }, m))
}
fn civil(ms: u64) -> (i32, u32) {
    // Howard Hinnant 的 civil_from_days
    let z = (ms / 86_400_000) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    ((yoe + era * 400 + (m <= 2) as i64) as i32, m as u32)
}

impl Core {
    pub fn watchtower(&self) -> Result<Value> {
        let breach = self.local_get("breach")?.unwrap_or(json!({}));
        let items: Vec<&Item> = self.items()?.filter(|i| i.active()).collect();
        let mut by_pw: HashMap<&str, Vec<&Item>> = HashMap::new();
        let (mut weak, mut leaked, mut expiring) = (vec![], vec![], vec![]);
        let (ny, nm) = civil(crate::store::now_ms());
        for i in &items {
            if let Some(p) = i.field("password") {
                if matches!(i.kind.as_str(), "login" | "password" | "server" | "database" | "email" | "wifi") {
                    if generator::strength(p).0 < 3 { weak.push(i.id.clone()) }
                    if breach["found"][sha1_hex(p)].as_u64().unwrap_or(0) > 0 { leaked.push(i.id.clone()) }
                    by_pw.entry(p).or_default().push(i);
                }
            }
            if let Some((y, m)) = i.field("expires").and_then(year_month) {
                if (y * 12 + m as i32) - (ny * 12 + nm as i32) <= 2 { expiring.push(i.id.clone()) }
            }
        }
        let reused: Vec<Vec<String>> = by_pw.into_values().filter(|v| v.len() > 1).map(|v| v.iter().map(|i| i.id.clone()).collect()).collect();
        let reused_ids: Vec<String> = reused.iter().flatten().cloned().collect();
        let total = items.iter().filter(|i| i.field("password").is_some()).count();
        // 泄露最严重，其次重复与弱密码
        let bad = leaked.len() as f64 + reused_ids.len() as f64 * 0.7 + weak.len() as f64 * 0.7;
        let score = if total == 0 { 100 } else { ((1.0 - (bad / total as f64).min(1.0)) * 100.0).round() as u32 };
        Ok(json!({
            "score": score, "total": total, "breach_checked": breach["at"],
            "leaked": leaked, "reused": reused_ids, "reused_groups": reused, "weak": weak,
            "expiring": expiring,
        }))
    }

    /// 泄露检查只会把 SHA-1 的前 5 位发出去（k-匿名）
    pub fn breach_prefixes(&self) -> Result<Vec<String>> {
        Ok(self.items()?.filter(|i| i.active()).filter_map(|i| i.field("password")).map(|p| sha1_hex(p)[..5].to_string()).collect::<BTreeSet<_>>().into_iter().collect())
    }
    pub fn breach_apply(&self, ranges: &Map<String, Value>) -> Result<()> {
        let mut found = Map::new();
        for h in self.items()?.filter_map(|i| i.field("password")).map(sha1_hex) {
            let n = ranges.get(&h[..5]).and_then(Value::as_str).and_then(|body| {
                body.lines().find_map(|l| l.trim().split_once(':').filter(|(s, _)| s.eq_ignore_ascii_case(&h[5..])).and_then(|(_, n)| n.parse::<u64>().ok()))
            });
            if let Some(n) = n.filter(|n| *n > 0) {
                found.insert(h, json!(n));
            }
        }
        self.local_set("breach", &json!({"at": crate::store::now_ms(), "found": found}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates() {
        assert_eq!(year_month("03/27"), Some((2027, 3)));
        assert_eq!(year_month("2027-03-15"), Some((2027, 3)));
        assert_eq!(year_month("abc"), None);
        assert_eq!(civil(951_782_400_000), (2000, 2)); // 2000-02-29
    }
}
