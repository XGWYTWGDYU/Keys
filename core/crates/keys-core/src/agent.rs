//! SSH agent：`ssh`、`git` 直接使用库里的密钥，私钥不落盘。每次签名都要在客户端确认。
use crate::{api::Shared, ssh};
use serde_json::json;
use std::{io::{Read, Write}, os::unix::net::UnixStream, sync::Arc};

const FAILURE: &[u8] = &[5];

fn take<'a>(b: &mut &'a [u8]) -> Option<&'a [u8]> {
    let n = u32::from_be_bytes(b.get(..4)?.try_into().ok()?) as usize;
    let v = b.get(4..4 + n)?;
    *b = &b[4 + n..];
    Some(v)
}

pub fn serve(shared: Arc<Shared>, mut c: UnixStream) {
    loop {
        let mut len = [0u8; 4];
        if c.read_exact(&mut len).is_err() {
            return;
        }
        let n = u32::from_be_bytes(len) as usize;
        if n == 0 || n > 256 * 1024 {
            return;
        }
        let mut req = vec![0u8; n];
        if c.read_exact(&mut req).is_err() {
            return;
        }
        let resp = handle(&shared, &req).unwrap_or_else(|| FAILURE.to_vec());
        if c.write_all(&ssh::put(&resp)).is_err() {
            return;
        }
    }
}

fn handle(shared: &Shared, req: &[u8]) -> Option<Vec<u8>> {
    let ids = shared.core().ssh_identities();
    let ids = match ids {
        Ok(v) => v,
        Err(_) => {
            shared.emit(json!({"event": "unlock", "reason": "SSH 客户端请求使用密钥"}));
            return None;
        }
    };
    match req[0] {
        11 => {
            let mut out = vec![12];
            out.extend((ids.len() as u32).to_be_bytes());
            for i in &ids {
                out.extend(ssh::put(&i.blob));
                out.extend(ssh::put(i.title.as_bytes()));
            }
            Some(out)
        }
        13 => {
            let mut b = &req[1..];
            let (blob, data) = (take(&mut b)?, take(&mut b)?);
            let flags = u32::from_be_bytes(b.get(..4)?.try_into().ok()?);
            let id = ids.into_iter().find(|i| i.blob == blob)?;
            let ok = shared.approve(json!({"kind": "ssh", "title": id.title, "detail": ssh::fingerprint(blob)}));
            if !ok {
                return None;
            }
            let sig = shared.core().ssh_sign(&id.item, data, flags).ok()?;
            Some([&[14u8][..], &ssh::put(&sig)].concat())
        }
        _ => None,
    }
}
