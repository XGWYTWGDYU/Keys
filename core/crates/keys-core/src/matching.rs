//! 网址匹配：只认可注册域名（eTLD+1），防止 paypal.com.evil.io 之类的钓鱼。
use url::Url;

pub fn parse(s: &str) -> Option<Url> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if s.contains("://") { Url::parse(s).ok() } else { Url::parse(&format!("https://{s}")).ok() }
}
pub fn host(s: &str) -> Option<String> {
    parse(s)?.host_str().map(|h| h.trim_end_matches('.').to_lowercase())
}
pub fn registrable(host: &str) -> Option<String> {
    let host = host.trim_end_matches('.');
    if host.parse::<std::net::IpAddr>().is_ok() || !host.contains('.') {
        return None;
    }
    psl::domain_str(host).map(|s| s.to_string())
}

/// 0 = 不匹配；越大越贴切
pub fn score(saved: &str, page: &str) -> u8 {
    let (Some(a), Some(b)) = (parse(saved), parse(page)) else { return 0 };
    let (Some(ha), Some(hb)) = (host(saved), host(page)) else { return 0 };
    // 保存时是 https，页面却是明文 http：拒绝，避免被降级后偷走密码
    if a.scheme() == "https" && b.scheme() == "http" && !is_local(&hb) {
        return 0;
    }
    if ha == hb {
        return if a.port_or_known_default() == b.port_or_known_default() { 3 } else { 2 };
    }
    match (registrable(&ha), registrable(&hb)) {
        (Some(x), Some(y)) if x == y => 1,
        _ => 0,
    }
}
/// 去哪里找网站图标，第一个同时是缓存用的名字。内网地址不去打扰
pub fn icon_hosts(url: &str) -> Vec<String> {
    let Some(h) = parse(url).filter(|u| matches!(u.scheme(), "http" | "https")).and_then(|_| host(url)) else { return vec![] };
    const PRIVATE: [&str; 9] = ["local", "lan", "home", "internal", "arpa", "test", "example", "invalid", "localhost"];
    let Some(top) = registrable(&h).filter(|_| !PRIVATE.contains(&h.rsplit('.').next().unwrap_or(""))) else { return vec![] };
    let mut v = vec![h.strip_prefix("www.").unwrap_or(&h).to_string()];
    for x in [format!("www.{top}"), top] { if !v.contains(&x) { v.push(x) } }
    v
}
pub fn is_local(host: &str) -> bool {
    host == "localhost" || host.ends_with(".localhost") || host == "127.0.0.1" || host == "[::1]"
}

/// WebAuthn：rpId 必须等于来源主机，或是它的可注册后缀
pub fn rp_allowed(origin: &str, rp_id: &str) -> bool {
    let Some(u) = Url::parse(origin).ok() else { return false };
    let Some(h) = u.host_str().map(str::to_lowercase) else { return false };
    if u.scheme() != "https" && !is_local(&h) {
        return false;
    }
    let rp = rp_id.to_lowercase();
    if h == rp {
        return true;
    }
    h.ends_with(&format!(".{rp}")) && registrable(&rp).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn phishing_hosts_do_not_match() {
        assert_eq!(score("https://paypal.com", "https://paypal.com.evil.io/login"), 0);
        assert_eq!(score("https://a.github.io", "https://b.github.io"), 0);
        assert_eq!(score("https://bank.com", "http://bank.com"), 0);
        assert_eq!(score("github.com", "https://gist.github.com/x"), 1);
        assert_eq!(score("https://github.com", "https://github.com/login"), 3);
        assert_eq!(score("https://foo.co.uk", "https://bar.co.uk"), 0);
    }
    #[test]
    fn rp_rules() {
        assert!(rp_allowed("https://login.example.com", "example.com"));
        assert!(!rp_allowed("https://example.com", "login.example.com"));
        assert!(!rp_allowed("https://evil.com", "example.com"));
        assert!(!rp_allowed("https://foo.co.uk", "co.uk"));
        assert!(!rp_allowed("http://example.com", "example.com"));
        assert!(rp_allowed("http://localhost:8080", "localhost"));
    }
}
