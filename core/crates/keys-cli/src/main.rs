//! 救援工具：同时支持备份 (.keysbackup) 与导出 (.keysexport) 文件。没有苹果设备、没有 Keys 客户端，也能用主密码或恢复码打开备份。
use keys_core::{api::Shared, crypto::b64, portable};
use serde_json::{json, Value};
use std::{env, fs, io::Write, os::unix::fs::OpenOptionsExt, process::exit};

const USAGE: &str = "用法：
  keys info   <备份文件>                       查看备份信息（不需要密码）
  keys list   <备份文件> [--recovery]          列出条目
  keys show   <备份文件> <名称或编号> [--recovery]  显示一个条目的全部内容
  keys export <备份文件> <输出.json> [--recovery]   导出全部内容为明文 JSON

密码从终端读取，也可以用环境变量 KEYS_PASSWORD 传入。";

fn die(m: impl std::fmt::Display) -> ! {
    eprintln!("{m}");
    exit(1)
}

fn main() {
    let mut a: Vec<String> = env::args().skip(1).collect();
    let recovery = a.iter().any(|x| x == "--recovery");
    a.retain(|x| x != "--recovery");
    let (Some(cmd), Some(file)) = (a.first().cloned(), a.get(1).cloned()) else {
        die(USAGE)
    };
    let data = fs::read(&file).unwrap_or_else(|e| die(format!("无法读取 {file}：{e}")));
    let dir = env::temp_dir().join(format!("keys-rescue-{}", std::process::id()));
    let core = Shared::open(&dir).unwrap_or_else(|e| die(e));
    let call = |v: Value| -> Value {
        let r: Value = serde_json::from_str(&core.call(&v.to_string())).unwrap();
        if let Some(m) = r["error"]["msg"].as_str() {
            let _ = fs::remove_dir_all(&dir);
            die(m);
        }
        r["ok"].clone()
    };
    let is_export = portable::is_export(&data);
    if cmd == "info" && is_export {
        let i = call(json!({"op": "portable_inspect", "data": b64(&data)}));
        println!(
            "导出文件\n条目：{}\n通行密钥：{}",
            i["items"], i["passkeys"]
        );
        let _ = fs::remove_dir_all(&dir);
        return;
    }
    if cmd == "info" {
        let i = call(json!({"op": "backup_inspect", "data": b64(&data)}));
        println!(
            "来自：{}\n条目：{}\n恢复码：{}",
            i["device"].as_str().unwrap_or(""),
            i["items"],
            if i["recovery"] == true {
                "可用"
            } else {
                "未设置"
            }
        );
        let _ = fs::remove_dir_all(&dir);
        return;
    }
    let secret = env::var("KEYS_PASSWORD").unwrap_or_else(|_| {
        rpassword::prompt_password(if recovery {
            "恢复码："
        } else {
            "主密码："
        })
        .unwrap_or_else(|e| die(e))
    });
    // 临时库里仍是密文，用完即删
    if is_export {
        call(
            json!({"op": "create", "password": keys_core::crypto::human_code(24), "name": "救援工具", "platform": "cli"}),
        );
        call(json!({"op": "portable_import", "data": b64(&data), "password": secret}));
    } else {
        call(
            json!({"op": "restore", "data": b64(&data), "secret": secret, "recovery": recovery, "name": "救援工具", "platform": "cli"}),
        );
    }
    match cmd.as_str() {
        "list" => {
            for i in call(json!({"op": "list"})).as_array().unwrap() {
                println!(
                    "{}  {:<10} {}  {}",
                    &i["id"].as_str().unwrap()[..8],
                    i["kind"].as_str().unwrap(),
                    i["title"].as_str().unwrap(),
                    i["subtitle"].as_str().unwrap_or("")
                );
            }
        }
        "show" => {
            let q = a.get(2).cloned().unwrap_or_default();
            for i in call(json!({"op": "list"}))
                .as_array()
                .unwrap()
                .iter()
                .filter(|i| {
                    !q.is_empty()
                        && (i["id"].as_str().unwrap().starts_with(&q)
                            || i["title"].as_str().unwrap().contains(&q))
                })
            {
                println!(
                    "{}",
                    serde_json::to_string_pretty(
                        &call(json!({"op": "get", "id": i["id"]}))["item"]
                    )
                    .unwrap()
                );
            }
        }
        "export" => {
            let Some(out) = a.get(2) else {
                let _ = fs::remove_dir_all(&dir);
                die(USAGE)
            };
            let all: Vec<Value> = call(json!({"op": "list"}))
                .as_array()
                .unwrap()
                .iter()
                .map(|i| call(json!({"op": "get", "id": i["id"]}))["item"].clone())
                .collect();
            let r = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(out)
                .and_then(|mut f| f.write_all(&serde_json::to_vec_pretty(&all).unwrap()));
            let _ = fs::remove_dir_all(&dir);
            if let Err(e) = r {
                die(format!("无法写入 {out}：{e}"))
            }
            println!("已导出 {} 个条目。这个文件是明文，用完请删除。", all.len());
            return;
        }
        _ => {
            let _ = fs::remove_dir_all(&dir);
            die(USAGE)
        }
    }
    let _ = fs::remove_dir_all(&dir);
}
