//! 把备份文件放到 SMB 服务器。备份本身已经加密，这里只负责搬运；
//! 登录信息用保险库的本机密钥加密保存，不同步，也不会交还给界面。
use crate::error::*;
use serde::{Deserialize, Serialize};
use smb2::{ClientConfig, ErrorKind, SmbClient, Tree};
use std::time::Duration;

const KEEP: usize = 10;

#[derive(Clone, Serialize, Deserialize)]
pub struct Target {
    pub url: String,
    pub user: String,
    pub password: String,
}

struct Place {
    addr: String,
    share: String,
    dirs: Vec<String>,
}

/// smb://主机[:端口]/共享/文件夹，也接受 \\主机\共享 和省略 smb:// 的写法
fn parse(s: &str) -> Result<Place> {
    let bad = || Error::new("smb_url", "地址应当像 smb://nas.local/共享/文件夹");
    let s = s.trim().replace('\\', "/");
    let s = if s.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("smb:")) { &s[4..] } else { &s[..] };
    let mut p = s.split('/').filter(|x| !x.is_empty()).map(|x| percent(x));
    let host = p.next().ok_or_else(bad)?;
    let share = p.next().ok_or_else(bad)?;
    let dirs: Vec<String> = p.collect();
    if host.contains(['@', ' ', '?', '#']) || host.ends_with(':') || dirs.iter().any(|d| d == "." || d == "..") {
        return Err(bad());
    }
    // 自带端口的（含 [IPv6]:端口）原样使用
    let has_port = host.rsplit_once(':').is_some_and(|(h, n)| n.parse::<u16>().is_ok() && (!h.contains(':') || h.ends_with(']')));
    let addr = if has_port { host } else if host.contains(':') && !host.starts_with('[') { format!("[{host}]:445") } else { format!("{host}:445") };
    Ok(Place { addr, share, dirs })
}
fn percent(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => { out.push(v); i += 3 }
            (c, _) => { out.push(c); i += 1 }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.into())
}
/// 换了服务器就必须重新输入密码，不能把旧密码发给新主机
pub fn same_server(a: &Target, url: &str, user: &str) -> bool {
    a.user == user && matches!((parse(&a.url), parse(url)), (Ok(x), Ok(y)) if x.addr.eq_ignore_ascii_case(&y.addr))
}

fn explain(e: smb2::Error) -> Error {
    let m = match e.kind() {
        ErrorKind::AuthRequired | ErrorKind::GuestSessionRefused => "用户名或密码不正确",
        ErrorKind::AccessDenied => "这个账户没有写入权限",
        ErrorKind::NotFound => "找不到这个共享",
        ErrorKind::DiskFull => "服务器空间已满",
        ErrorKind::ConnectionLost | ErrorKind::TimedOut | ErrorKind::Io => "连不上服务器",
        ErrorKind::SignatureInvalid => "服务器的回应未通过校验",
        _ => return Error::new("smb", format!("服务器拒绝了操作：{e}")),
    };
    Error::new("smb", m)
}

async fn open(t: &Target) -> Result<(SmbClient, Tree, String)> {
    let p = parse(&t.url)?;
    let (domain, user) = t.user.split_once('\\').unwrap_or(("", &t.user));
    let c = ClientConfig {
        addr: p.addr,
        username: user.into(),
        password: t.password.clone(),
        domain: domain.into(),
        timeout: Duration::from_secs(8),
        response_timeout: Some(Duration::from_secs(20)),
        auto_reconnect: false,
        ..Default::default()
    };
    let mut c = SmbClient::connect(c).await.map_err(explain)?;
    let tree = c.connect_share(&p.share).await.map_err(explain)?;
    let mut dir = String::new();
    for d in &p.dirs {
        dir += d;
        match c.create_directory(&tree, &dir).await {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(explain(e)),
            _ => dir.push('/'),
        }
    }
    Ok((c, tree, dir))
}
/// 先写临时名、核对大小再改名：中途断网不会留下看似完整的坏备份
async fn put(c: &mut SmbClient, tree: &mut Tree, dir: &str, name: &str, data: &[u8]) -> Result<()> {
    let (tmp, to) = (format!("{dir}{name}.part"), format!("{dir}{name}"));
    if let Err(e) = c.write_file_pipelined(tree, &tmp, data).await {
        let _ = c.delete_file(tree, &tmp).await;
        return Err(explain(e));
    }
    let size = c.stat(tree, &tmp).await.map_err(explain)?.size;
    if size != data.len() as u64 {
        let _ = c.delete_file(tree, &tmp).await;
        return err("smb", "没有写完整，请重试");
    }
    let _ = c.delete_file(tree, &to).await;
    c.rename(tree, &tmp, &to).await.map_err(explain)
}

fn block<T>(f: impl std::future::Future<Output = Result<T>>) -> Result<T> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    rt.block_on(async { tokio::time::timeout(Duration::from_secs(120), f).await.unwrap_or_else(|_| err("smb", "服务器太久没有回应")) })
}

/// 登录并实际写删一个小文件，确认真的能用
pub fn test(t: &Target) -> Result<()> {
    block(async {
        let (mut c, mut tree, dir) = open(t).await?;
        let name = format!(".keys-{}", uuid::Uuid::new_v4().simple());
        put(&mut c, &mut tree, &dir, &name, b"keys").await?;
        c.delete_file(&tree, &format!("{dir}{name}")).await.map_err(explain)
    })
}
/// `mine` 是这台设备的文件名结尾：只清理自己的旧备份，不碰别的设备和别的文件
pub fn upload(t: &Target, name: &str, mine: &str, data: &[u8]) -> Result<()> {
    if name.contains(['/', '\\']) || mine.is_empty() || !name.ends_with(mine) {
        return err("format", "备份文件名不对");
    }
    block(async {
        let (mut c, mut tree, dir) = open(t).await?;
        put(&mut c, &mut tree, &dir, name, data).await?;
        let list = c.list_directory(&mut tree, dir.trim_end_matches('/')).await.map_err(explain)?;
        let mut old: Vec<String> = list.into_iter().map(|e| e.name).filter(|n| n.starts_with("Keys ") && n.ends_with(mine)).collect();
        old.sort_by(|a, b| b.cmp(a));
        for n in old.iter().skip(KEEP) {
            let _ = c.delete_file(&tree, &format!("{dir}{n}")).await;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses() {
        let p = parse("smb://nas.local/%E5%A4%87%E4%BB%BD/Keys/a").unwrap();
        assert_eq!((p.addr.as_str(), p.share.as_str(), p.dirs.len()), ("nas.local:445", "备份", 2));
        assert_eq!(parse(r"\\10.0.0.2\data").unwrap().addr, "10.0.0.2:445");
        assert_eq!(parse("nas:1445/x").unwrap().addr, "nas:1445");
        assert_eq!(parse("smb://[fe80::1]/x").unwrap().addr, "[fe80::1]:445");
        for bad in ["", "smb://nas", "smb://u:p@nas/x", "https://nas/x/y", "nas/x/../y"] { assert!(parse(bad).is_err(), "{bad}") }
        let t = Target { url: "smb://nas/x".into(), user: "u".into(), password: "p".into() };
        assert!(same_server(&t, "smb://NAS/other", "u") && !same_server(&t, "smb://evil/x", "u") && !same_server(&t, "smb://nas/x", "v"));
    }
}
