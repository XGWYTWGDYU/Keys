//! Chrome 原生消息宿主：标准输入输出 ↔ Keys 的 Unix 套接字。
//! 它不懂内容也不保存任何东西，只负责转发。
use serde_json::{json, Value};
use std::{env, io::{self, BufRead, BufReader, Read, Write}, os::unix::net::UnixStream};

const MAX_IN: usize = 1024 * 1024;

fn read_msg() -> Option<Value> {
    let mut n = [0u8; 4];
    io::stdin().read_exact(&mut n).ok()?;
    let n = u32::from_ne_bytes(n) as usize;
    if n > MAX_IN {
        return None;
    }
    let mut b = vec![0u8; n];
    io::stdin().read_exact(&mut b).ok()?;
    serde_json::from_slice(&b).ok()
}
fn write_msg(b: &[u8]) -> io::Result<()> {
    let mut o = io::stdout().lock();
    o.write_all(&(b.len() as u32).to_ne_bytes())?;
    o.write_all(b)?;
    o.flush()
}
fn relay(conn: &mut Option<BufReader<UnixStream>>, paths: &[String], m: &Value) -> io::Result<String> {
    if conn.is_none() {
        let mut last = io::Error::from(io::ErrorKind::NotFound);
        for p in paths {
            match UnixStream::connect(p) {
                Ok(s) => {
                    *conn = Some(BufReader::new(s));
                    break;
                }
                Err(e) => last = e,
            }
        }
        if conn.is_none() {
            return Err(last);
        }
    }
    let c = conn.as_mut().unwrap();
    c.get_mut().write_all(format!("{m}\n").as_bytes())?;
    let mut line = String::new();
    if c.read_line(&mut line)? == 0 {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(line)
}

fn main() {
    // 与主程序约定的位置：正式签名版在共享目录，本机签名版在 Application Support
    let paths: Vec<String> = match env::var("HOME") {
        Ok(h) => ["Group Containers/group.app.jorh5c95ec", "Application Support/Keys"].map(|d| format!("{h}/Library/{d}/b.sock")).into(),
        _ => return,
    };
    let mut conn = None;
    while let Some(m) = read_msg() {
        // 连接断开只在建立连接时重试；已经送达的请求绝不重发
        let had = conn.is_some();
        let mut r = relay(&mut conn, &paths, &m);
        if r.is_err() {
            conn = None;
            if had && matches!(&r, Err(e) if e.kind() == io::ErrorKind::BrokenPipe) {
                r = relay(&mut conn, &paths, &m);
            }
        }
        let out = r.unwrap_or_else(|_| json!({"id": m["id"], "error": {"code": "offline", "msg": "Keys 没有运行"}}).to_string());
        if write_msg(out.trim_end().as_bytes()).is_err() {
            return;
        }
    }
}
