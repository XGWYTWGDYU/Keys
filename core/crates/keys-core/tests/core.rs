use keys_core::{api::Shared, crypto::*};
use p256::ecdsa::{signature::Verifier, Signature, VerifyingKey};
use serde_json::{json, Value};
use std::{path::PathBuf, sync::Arc};

const PW: &str = "correct horse battery";

struct Dev(Arc<Shared>, PathBuf);
impl Dev {
    fn blank() -> Self {
        let d = std::env::temp_dir().join(format!("keys-test-{}", uuid::Uuid::new_v4().simple()));
        Dev(Shared::open(&d).unwrap(), d)
    }
    fn new(name: &str) -> Self {
        let d = Self::blank();
        d.ok(json!({"op":"create","password":PW,"name":name,"platform":"ios"}));
        d
    }
    fn raw(&self, v: Value) -> Value {
        serde_json::from_str(&self.0.call(&v.to_string())).unwrap()
    }
    #[track_caller]
    fn ok(&self, v: Value) -> Value {
        let r = self.raw(v.clone());
        assert!(r.get("ok").is_some(), "{v} -> {r}");
        r["ok"].clone()
    }
    #[track_caller]
    fn fails(&self, v: Value) -> String {
        let r = self.raw(v.clone());
        r["error"]["code"].as_str().unwrap_or_else(|| panic!("应当失败：{v} -> {r}")).to_string()
    }
    fn login(&self, title: &str, url: &str, user: &str, pw: &str) -> String {
        self.ok(json!({"op":"save","item":{"kind":"login","title":title,"urls":[url],"fields":[
            {"id":"username","label":"用户名","kind":"text","value":user},{"id":"password","label":"密码","kind":"secret","value":pw}]}})).as_str().unwrap().into()
    }
    fn item(&self, id: &str) -> Value {
        self.ok(json!({"op":"get","id":id}))["item"].clone()
    }
    fn titles(&self) -> Vec<String> {
        let mut v: Vec<String> = self.ok(json!({"op":"list"})).as_array().unwrap().iter().map(|i| i["title"].as_str().unwrap().into()).collect();
        v.sort();
        v
    }
}
impl Drop for Dev {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.1);
    }
}
fn field(i: &Value, id: &str) -> String {
    i["fields"].as_array().unwrap().iter().find(|f| f["id"] == id).map(|f| f["value"].as_str().unwrap().to_string()).unwrap_or_default()
}

/// 模拟网络：每次只送 `cut` 字节，检验分片处理
fn talk(a: &Dev, b: &Dev, join: Option<&str>, cut: usize) -> Result<(), String> {
    let dial = a.raw(json!({"op":"session_dial","code":join,"name":"B 设备","platform":"mac"}));
    if let Some(e) = dial["error"]["code"].as_str() { return Err(e.into()); }
    let (sa, sb) = (dial["ok"]["session"].clone(), b.ok(json!({"op":"session_accept"})));
    let mut inbox = [vec![], unb64(dial["ok"]["step"]["send"].as_str().unwrap()).unwrap()];
    let mut done = [false; 2];
    for _ in 0..100_000 {
        for (i, dev, sess) in [(1, b, &sb), (0, a, &sa)] {
            if inbox[i].is_empty() || done[i] { continue; }
            let n = inbox[i].len().min(cut);
            let chunk: Vec<u8> = inbox[i].drain(..n).collect();
            let r = dev.raw(json!({"op":"session_feed","session":sess,"data":b64(&chunk)}));
            if let Some(e) = r["error"]["code"].as_str() { return Err(e.into()); }
            inbox[1 - i].extend(unb64(r["ok"]["send"].as_str().unwrap()).unwrap());
            done[i] = r["ok"]["done"] == true;
        }
        if done == [true; 2] { return Ok(()); }
    }
    Err("stalled".into())
}
fn paired() -> (Dev, Dev) {
    let (a, b) = (Dev::new("A"), Dev::blank());
    let code = a.ok(json!({"op":"pair_begin"}))["code"].as_str().unwrap().to_string();
    talk(&b, &a, Some(&code.to_lowercase()), 1000).unwrap();
    (a, b)
}

#[test]
fn two_independent_ways_in() {
    let a = Dev::new("A");
    let id = a.login("GitHub", "https://github.com", "me", "s3cret-value");
    let vk = a.ok(json!({"op":"export_key","password":PW}));
    assert_eq!(a.fails(json!({"op":"export_key","password":"wrong-password"})), "wrong_password");
    a.ok(json!({"op":"lock"}));
    assert_eq!(a.fails(json!({"op":"list"})), "locked");
    assert_eq!(a.fails(json!({"op":"unlock","password":"wrong-password"})), "wrong_password");
    assert_eq!(a.fails(json!({"op":"unlock_key","key":b64(&[7u8;32])})), "key");
    // 只靠硬件封装解出的密钥
    a.ok(json!({"op":"unlock_key","key":vk}));
    assert_eq!(field(&a.item(&id), "password"), "s3cret-value");
    // 全新进程只靠主密码
    let again = Shared::open(&a.1).unwrap();
    assert!(again.call(&json!({"op":"unlock","password":PW}).to_string()).contains("unlocked"));
    // 改密码后旧密码失效，硬件封装仍有效
    a.ok(json!({"op":"change_password","old":PW,"new":"another password"}));
    a.ok(json!({"op":"lock"}));
    assert_eq!(a.fails(json!({"op":"unlock","password":PW})), "wrong_password");
    a.ok(json!({"op":"unlock_key","key":vk}));
    // 恢复码
    let code = a.ok(json!({"op":"create_recovery"}));
    a.ok(json!({"op":"lock"}));
    assert_eq!(a.fails(json!({"op":"unlock_recovery","code":"0000-0000","password":"brand new pass"})), "wrong_password");
    a.ok(json!({"op":"unlock_recovery","code":code.as_str().unwrap().to_lowercase(),"password":"brand new pass"}));
    a.ok(json!({"op":"lock"}));
    a.ok(json!({"op":"unlock","password":"brand new pass"}));
}

#[test]
fn nothing_readable_on_disk() {
    let a = Dev::new("A");
    let id = a.login("PlainTitleMarker", "https://marker.example", "usermarker", "PasswordMarker1");
    a.ok(json!({"op":"attach","id":id,"name":"f.txt","mime":"text/plain","data":b64(b"AttachmentMarker")}));
    let disk = std::fs::read(a.1.join("vault.db")).unwrap();
    for m in ["PlainTitleMarker", "marker.example", "usermarker", "PasswordMarker1", "AttachmentMarker"] {
        assert!(!disk.windows(m.len()).any(|w| w == m.as_bytes()), "明文落盘：{m}");
    }
}

#[test]
fn history_trash_purge() {
    let a = Dev::new("A");
    let id = a.login("X", "https://x.com", "u", "first-pass");
    let mut i = a.item(&id);
    i["fields"][1]["value"] = json!("second-pass");
    a.ok(json!({"op":"save","item":i}));
    assert_eq!(a.item(&id)["password_history"][0]["value"], "first-pass");
    let h = a.ok(json!({"op":"history","id":id}));
    assert_eq!(h.as_array().unwrap().len(), 2);
    assert_eq!(h[0]["device"], "A");
    a.ok(json!({"op":"purge","id":id}));
    assert_eq!(a.fails(json!({"op":"get","id":id})), "not_found");
    assert_eq!(a.ok(json!({"op":"history","id":id})).as_array().unwrap().len(), 0);
}

#[test]
fn pairing_and_sync() {
    let (a, b) = (Dev::new("A"), Dev::blank());
    let id = a.login("GitHub", "https://github.com", "me", "pw-one-two");
    a.ok(json!({"op":"attach","id":id,"name":"big.bin","mime":"application/octet-stream","data":b64(&vec![9u8; 300_000])}));
    let code = a.ok(json!({"op":"pair_begin"}))["code"].as_str().unwrap().to_string();
    talk(&b, &a, Some(&code), 7000).unwrap();
    assert_eq!(field(&b.item(&id), "password"), "pw-one-two");
    let blob = b.item(&id)["attachments"][0]["id"].clone();
    assert_eq!(unb64(b.ok(json!({"op":"file","id":blob})).as_str().unwrap()).unwrap().len(), 300_000);
    assert_eq!(a.ok(json!({"op":"devices"})).as_array().unwrap().len(), 2);
    assert_eq!(b.ok(json!({"op":"devices"})).as_array().unwrap().len(), 2);
    // 配对码只能用一次
    assert_eq!(talk(&Dev::blank(), &a, Some(&code), 7000).unwrap_err(), "pair_expired");
    // 同一个主密码在新设备上可用
    b.ok(json!({"op":"lock"}));
    b.ok(json!({"op":"unlock","password":PW}));
    // 双向增量，谁发起都一样
    a.login("FromA", "https://a.com", "a", "aaaaaaaa");
    b.login("FromB", "https://b.com", "b", "bbbbbbbb");
    talk(&a, &b, None, 333).unwrap();
    assert_eq!(a.titles(), b.titles());
    assert_eq!(a.titles().len(), 3);
    // 彻底删除会传播，且不会复活
    b.ok(json!({"op":"purge","id":id}));
    talk(&a, &b, None, 9999).unwrap();
    talk(&b, &a, None, 9999).unwrap();
    assert_eq!(a.titles(), ["FromA", "FromB"]);
    assert_eq!(a.fails(json!({"op":"file","id":blob})), "not_found");
    // 改主密码会同步
    a.ok(json!({"op":"change_password","old":PW,"new":"changed password"}));
    talk(&b, &a, None, 9999).unwrap();
    b.ok(json!({"op":"lock"}));
    assert_eq!(b.fails(json!({"op":"unlock","password":PW})), "wrong_password");
    b.ok(json!({"op":"unlock","password":"changed password"}));
}

#[test]
fn concurrent_edits_keep_both() {
    let (a, b) = paired();
    let id = a.login("S", "https://s.com", "u", "original-pw");
    talk(&a, &b, None, 9999).unwrap();
    for (d, p) in [(&a, "edited-on-a"), (&b, "edited-on-b")] {
        let mut i = d.item(&id);
        i["fields"][1]["value"] = json!(p);
        d.ok(json!({"op":"save","item":i}));
    }
    talk(&a, &b, None, 9999).unwrap();
    assert_eq!(a.item(&id), b.item(&id));
    assert_eq!(a.ok(json!({"op":"get","id":id}))["conflict"], true);
    let all = a.ok(json!({"op":"history","id":id})).to_string();
    assert!(all.contains("edited-on-a") && all.contains("edited-on-b"));
    // 再保存一次即解决，并同步到对方
    let i = b.item(&id);
    b.ok(json!({"op":"save","item":i}));
    talk(&b, &a, None, 9999).unwrap();
    assert_eq!(a.ok(json!({"op":"get","id":id}))["conflict"], false);
}

#[test]
fn strangers_and_revoked_devices_are_refused() {
    let (a, b) = paired();
    let x = Dev::new("Stranger");
    assert_eq!(talk(&x, &a, None, 9999).unwrap_err(), "untrusted");
    // 猜错五次后，正确的码也作废
    let code = a.ok(json!({"op":"pair_begin"}))["code"].as_str().unwrap().to_string();
    for _ in 0..5 {
        assert_eq!(talk(&Dev::blank(), &a, Some("0000-0000-0000"), 9999).unwrap_err(), "pair_code");
    }
    assert_eq!(talk(&Dev::blank(), &a, Some(&code), 9999).unwrap_err(), "pair_expired");
    // 移除设备
    let bid = b.ok(json!({"op":"status"}))["device_id"].clone();
    a.ok(json!({"op":"device_revoke","id":bid}));
    assert_eq!(talk(&b, &a, None, 9999).unwrap_err(), "revoked");
    assert_eq!(talk(&a, &b, None, 9999).unwrap_err(), "revoked");
    // 信标：同库认得出，外人认不出
    let c = a.ok(json!({"op":"beacon"}));
    assert_eq!(b.ok(json!({"op":"beacon_check","n":c["n"],"t":c["t"]})), true);
    assert_eq!(x.ok(json!({"op":"beacon_check","n":c["n"],"t":c["t"]})), false);
}

#[test]
fn third_device_converges_through_any_path() {
    let (a, b) = paired();
    let c = Dev::blank();
    let code = b.ok(json!({"op":"pair_begin"}))["code"].as_str().unwrap().to_string();
    talk(&c, &b, Some(&code), 9999).unwrap();
    c.login("FromC", "https://c.com", "c", "cccccccc");
    assert_eq!(talk(&c, &a, None, 9999).unwrap_err(), "untrusted"); // A 还没听说过 C
    talk(&c, &b, None, 9999).unwrap();
    talk(&a, &b, None, 9999).unwrap();
    talk(&c, &a, None, 9999).unwrap();
    assert_eq!(a.titles(), ["FromC"]);
}

#[test]
fn restored_device_can_pair_again() {
    let a = Dev::new("A");
    a.login("Old", "https://old.com", "u", "old-password");
    let data = a.ok(json!({"op":"backup"}));
    let b = Dev::blank();
    b.ok(json!({"op":"restore","data":data,"secret":PW,"name":"B"}));
    a.login("AfterBackup", "https://a.com", "u", "from-a-pass");
    b.login("Restored", "https://b.com", "u", "from-b-pass");
    // 名册里没有它，不能直接同步；用配对码重新登记后两边合并
    assert_eq!(talk(&b, &a, None, 9999).unwrap_err(), "untrusted");
    let code = a.ok(json!({"op":"pair_begin"}))["code"].as_str().unwrap().to_string();
    talk(&b, &a, Some(&code), 9999).unwrap();
    talk(&b, &a, None, 9999).unwrap();
    for d in [&a, &b] {
        let mut t = d.titles();
        t.sort();
        assert_eq!(t, ["AfterBackup", "Old", "Restored"]);
    }
    // 别的保险库拿着正确的码也混不进来
    let x = Dev::new("X");
    let code = a.ok(json!({"op":"pair_begin"}))["code"].as_str().unwrap().to_string();
    assert_eq!(talk(&x, &a, Some(&code), 9999).unwrap_err(), "exists");
}

#[test]
fn backup_restores_without_the_device() {
    let a = Dev::new("A");
    let id = a.login("Keep", "https://keep.com", "u", "keep-this-pw");
    a.ok(json!({"op":"attach","id":id,"name":"n","mime":"","data":b64(b"file-body")}));
    let code = a.ok(json!({"op":"create_recovery"}));
    let data = a.ok(json!({"op":"backup"}));
    let b = Dev::blank();
    assert_eq!(b.ok(json!({"op":"backup_inspect","data":data}))["items"], 1);
    assert_eq!(b.fails(json!({"op":"restore","data":data,"secret":"not the password"})), "wrong_password");
    b.ok(json!({"op":"restore","data":data,"secret":PW,"name":"New"}));
    assert_eq!(field(&b.item(&id), "password"), "keep-this-pw");
    assert_ne!(a.ok(json!({"op":"status"}))["device_id"], b.ok(json!({"op":"status"}))["device_id"]);
    let c = Dev::blank();
    c.ok(json!({"op":"restore","data":data,"secret":code,"recovery":true}));
    assert_eq!(c.titles(), ["Keep"]);
    // 改动一个字节就拒绝，而且不留半成品
    let mut bad = unb64(data.as_str().unwrap()).unwrap();
    let n = bad.len();
    bad[n - 5] ^= 1;
    let d = Dev::blank();
    assert_eq!(d.fails(json!({"op":"restore","data":b64(&bad),"secret":PW})), "decrypt");
    assert_eq!(d.ok(json!({"op":"status"}))["state"], "empty");
    // 恢复后的设备重新配对即可继续同步
    let pc = a.ok(json!({"op":"pair_begin"}))["code"].as_str().unwrap().to_string();
    b.login("New", "https://n.com", "u", "nnnnnnnn");
    talk(&b, &a, Some(&pc), 9999).unwrap();
    assert_eq!(a.titles(), ["Keep", "New"]);
}

/// ML-DSA：从 COSE 与 SPKI 两处取公钥，结果必须一致且能验签
fn verify_pq(reg: &Value, asr: &Value, hash: &[u8], alg: i32) {
    use ml_dsa::{signature::Verifier as _, MlDsa44, MlDsa65, MlDsa87, Signature as Sig, VerifyingKey as Vk};
    let get = |v: &Value, k: &str| unb64url(v[k].as_str().unwrap()).unwrap();
    let ad = get(reg, "auth_data");
    let cose = &ad[55 + 16..];
    let raw = &cose[10..];
    let spki = get(reg, "public_key");
    assert_eq!(&spki[22..], raw);
    assert_eq!(u16::from_be_bytes([spki[2], spki[3]]) as usize, spki.len() - 4);
    let k: std::collections::BTreeMap<i32, ciborium::Value> = ciborium::from_reader(cose).unwrap();
    assert_eq!((k[&1].as_integer(), k[&3].as_integer()), (Some(7.into()), Some(alg.into())));
    assert_eq!(k[&-1].as_bytes().unwrap(), raw);
    let att: ciborium::Value = ciborium::from_reader(&get(reg, "attestation_object")[..]).unwrap();
    assert!(att.as_map().unwrap().iter().any(|(_, v)| v.as_bytes() == Some(&ad)));
    let (m, sig) = ([get(asr, "auth_data"), hash.to_vec()].concat(), get(asr, "signature"));
    macro_rules! check { ($p:ty) => {{
        let vk = Vk::<$p>::decode(&raw.try_into().unwrap());
        assert!(vk.verify(&m, &Sig::<$p>::try_from(&sig[..]).unwrap()).is_ok());
        assert!(vk.verify(b"other", &Sig::<$p>::try_from(&sig[..]).unwrap()).is_err());
    }}}
    match alg { -48 => check!(MlDsa44), -49 => check!(MlDsa65), _ => check!(MlDsa87) }
}

#[test]
fn passkeys_prefer_post_quantum() {
    let a = Dev::new("A");
    let h = sha256(b"client data");
    let make = |user: &str, algs: Value| a.ok(json!({"op":"passkey_create","rp_id":"example.com","user_handle":b64url(user.as_bytes()),"user_name":user,"algs":algs}));
    for (algs, want) in [(json!([-7, -257, -49]), -49), (json!([-7, -48]), -48), (json!([-50, -7]), -50)] {
        let reg = make(&format!("u{want}"), algs);
        assert_eq!(reg["alg"], want);
        let asr = a.ok(json!({"op":"passkey_assert","rp_id":"example.com","credential_id":reg["credential_id"],"client_hash":b64url(&h)}));
        verify_pq(&reg, &asr, &h, want);
    }
    // 网站只认老算法时才退回 ES256；连 ES256 都不收就明确拒绝
    assert_eq!(make("old", json!([-257, -7]))["alg"], -7);
    assert_eq!(a.fails(json!({"op":"passkey_create","rp_id":"example.com","user_handle":"dQ","algs":[-257]})), "passkey");
    // 没有 alg 字段的旧数据按 ES256 处理
    let p: keys_core::model::Passkey = serde_json::from_value(json!({"credential_id":"a","rp_id":"b","rp_name":"","user_handle":"","user_name":"","user_display":"","private_key":"","created":0})).unwrap();
    assert_eq!(p.alg, -7);
}

#[test]
fn late_code_crack_is_useless() {
    // 攻击者冒充新设备，拿到了可以离线试码的密文，但算出配对码时窗口已经关了
    for (op, want) in [("pair_cancel", "pair_expired"), ("pair_begin", "pair_expired")] {
        let a = Dev::new("A");
        let code = a.ok(json!({"op":"pair_begin"}))["code"].as_str().unwrap().to_string();
        let x = Dev::blank();
        let d = x.ok(json!({"op":"session_dial","code":code,"name":"X","platform":"mac"}));
        let s = a.ok(json!({"op":"session_accept"}));
        let hello = a.ok(json!({"op":"session_feed","session":s,"data":d["step"]["send"]}));
        a.ok(json!({"op":op}));
        let join = x.ok(json!({"op":"session_feed","session":d["session"],"data":hello["send"]}));
        assert_eq!(a.fails(json!({"op":"session_feed","session":s,"data":join["send"]})), want);
        assert_eq!(x.ok(json!({"op":"status"}))["state"], "empty");
    }
}

#[test]
fn garbage_on_the_wire_never_panics() {
    let a = Dev::new("A");
    a.ok(json!({"op":"pair_begin"}));
    for n in [0usize, 1, 2, 3, 40, 1567, 1586, 1600, 4000] {
        for tag in [&b"P2"[..], b"S2", b"P1", b"??"] {
            let body = [tag, &vec![0xffu8; n][..]].concat();
            let s = a.ok(json!({"op":"session_accept"}));
            let r = a.raw(json!({"op":"session_feed","session":s,"data":b64(&[&(body.len() as u32).to_be_bytes()[..], &body].concat())}));
            assert_ne!(r["error"]["code"], "panic", "{n}");
        }
    }
    assert_eq!(a.ok(json!({"op":"status"}))["state"], "unlocked");
}

fn verify_passkey(reg: &Value, asr: &Value, hash: &[u8], rp: &str) {
    let g = |v: &Value, k: &str| unb64url(v[k].as_str().unwrap()).unwrap();
    let auth = g(reg, "auth_data");
    assert_eq!(&auth[..32], &sha256(rp.as_bytes()));
    assert_eq!(auth[32], 0x5d);
    let cbor: ciborium::Value = ciborium::from_reader(&g(reg, "attestation_object")[..]).unwrap();
    assert_eq!(cbor.as_map().unwrap().len(), 3);
    let cose: ciborium::Value = ciborium::from_reader(&auth[55 + 16..]).unwrap();
    let m = cose.as_map().unwrap();
    let pt = [&[4u8][..], m[3].1.as_bytes().unwrap(), m[4].1.as_bytes().unwrap()].concat();
    let vk = VerifyingKey::from_sec1_bytes(&pt).unwrap();
    let sig = Signature::from_der(&g(asr, "signature")).unwrap();
    vk.verify(&[&g(asr, "auth_data")[..], hash].concat(), &sig).unwrap();
}

#[test]
fn passkeys_verify_and_travel() {
    let a = Dev::new("A");
    let id = a.login("Example", "https://example.com", "me@example.com", "password-1");
    let reg = a.ok(json!({"op":"passkey_create","rp_id":"example.com","rp_name":"Example","user_handle":b64url(b"uid-1"),"user_name":"me@example.com"}));
    assert_eq!(reg["item"], json!(id), "同账号的通行密钥应并入已有登录");
    let h = sha256(b"client data");
    let sign = |d: &Dev| d.ok(json!({"op":"passkey_assert","rp_id":"example.com","credential_id":reg["credential_id"],"client_hash":b64url(&h)}));
    verify_passkey(&reg, &sign(&a), &h, "example.com");
    assert_eq!(a.fails(json!({"op":"passkey_assert","rp_id":"evil.com","credential_id":reg["credential_id"],"client_hash":b64url(&h)})), "not_found");

    // 自有导出：通行密钥、附件、邮箱关联都能进另一个保险库，而且还能签名
    a.ok(json!({"op":"attach","id":id,"name":"n.txt","mime":"text/plain","data":b64(b"hello")}));
    let mail = a.ok(json!({"op":"save","item":{"kind":"email","title":"主邮箱","fields":[{"id":"username","label":"","kind":"email","value":"me@example.com"}],
        "registrations":[{"site":"Example","item":id,"passkey":reg["credential_id"]},{"site":"某论坛","note":"2019 年注册"}]}}));
    assert_eq!(a.fails(json!({"op":"portable_export","password":"short"})), "weak_password");
    let file = a.ok(json!({"op":"portable_export","password":"export password"}));
    let bytes = unb64(file.as_str().unwrap()).unwrap();
    assert!(!bytes.windows(9).any(|w| w == b"me@exampl"));
    let b = Dev::new("Other vault");
    b.login("Mine", "https://mine.com", "x", "mine-mine");
    assert_eq!(b.fails(json!({"op":"portable_import","data":file,"password":"wrong password"})), "wrong_password");
    assert_eq!(b.ok(json!({"op":"portable_import","data":file,"password":"export password"})), json!({"imported":2,"skipped":0}));
    verify_passkey(&reg, &sign(&b), &h, "example.com");
    let att = b.item(&id)["attachments"][0]["id"].clone();
    assert_eq!(b.ok(json!({"op":"file","id":att})), json!(b64(b"hello")));
    assert_eq!(b.item(mail.as_str().unwrap())["registrations"][0]["item"], json!(id));
    // 再导一次全部跳过
    assert_eq!(b.ok(json!({"op":"portable_import","data":file,"password":"export password"}))["imported"], 0);
    // 只导出邮箱：关联断开，文字保留
    let only = a.ok(json!({"op":"portable_export","password":"export password","ids":[mail]}));
    let c = Dev::new("C");
    c.ok(json!({"op":"portable_import","data":only,"password":"export password"}));
    let r = c.item(mail.as_str().unwrap())["registrations"].clone();
    assert_eq!((r[0]["site"].as_str(), r[0].get("item")), (Some("Example"), None));
    assert_eq!(r[1]["note"], "2019 年注册");
}

#[test]
fn email_register() {
    let a = Dev::new("A");
    let g = a.login("GitHub", "https://github.com", "Me@Mail.com", "pppppppp");
    a.login("Other", "https://o.com", "someone@else.com", "qqqqqqqq");
    let m = a.ok(json!({"op":"save","item":{"kind":"email","title":"M","fields":[{"id":"username","label":"","kind":"email","value":"me@mail.com"}]}}));
    let s = a.ok(json!({"op":"email_suggestions","id":m}));
    assert_eq!(s.as_array().unwrap().len(), 1);
    assert_eq!(s[0]["item"], json!(g));
    let mut i = a.item(m.as_str().unwrap());
    i["registrations"] = json!([{"site":"GitHub","item":g}, {"site":"没有绑定的网站"}]);
    a.ok(json!({"op":"save","item":i}));
    assert_eq!(a.ok(json!({"op":"email_suggestions","id":m})).as_array().unwrap().len(), 0);
    assert_eq!(a.ok(json!({"op":"registered_in","id":g}))[0]["id"], m);
    // 关联的条目删掉后，记录还在
    a.ok(json!({"op":"purge","id":g}));
    assert_eq!(a.item(m.as_str().unwrap())["registrations"][0]["site"], "GitHub");
}

#[test]
fn apple_csv_import() {
    let a = Dev::new("A");
    let csv = "\u{feff}Title,URL,Username,Password,Notes,OTPAuth\r\nexample.com (me),https://example.com/,me,\"p,w\"\"1\",\"line1\nline2\",otpauth://totp/x?secret=GEZDGNBVGY3TQOJQ&period=30\r\n无网址,,u2,pw2,,\r\n";
    let r = a.ok(json!({"op":"import","format":"csv","data":b64(csv.as_bytes())}));
    assert_eq!(r, json!({"imported":2,"skipped":0,"bad_passkeys":0}));
    let id = a.ok(json!({"op":"list"})).as_array().unwrap().iter().find(|i| i["title"] == "example.com").unwrap()["id"].as_str().unwrap().to_string();
    let i = a.item(&id);
    assert_eq!(field(&i, "password"), "p,w\"1");
    assert_eq!(i["notes"], "line1\nline2");
    assert_eq!(a.ok(json!({"op":"totp","secret":field(&i, "otp")}))["period"], 30);
    assert_eq!(a.ok(json!({"op":"import","format":"csv","data":b64(csv.as_bytes())}))["skipped"], 2);
    // 自己导出的 CSV 也用苹果的列名，能原样导回
    let out = a.ok(json!({"op":"export","format":"csv"}));
    let b = Dev::new("B");
    assert_eq!(b.ok(json!({"op":"import","format":"csv","data":out}))["imported"], 2);
    assert_eq!(a.fails(json!({"op":"import","format":"csv","data":b64(b"a,b\n1,2\n")})), "import");
}

#[test]
fn watchtower_finds_problems() {
    let a = Dev::new("A");
    let w = a.login("Weak", "http://weak.com", "u", "password");
    a.login("R1", "https://r1.com", "u", "Same-Strong-9x!kQ");
    a.login("GitHub", "https://github.com", "u", "Same-Strong-9x!kQ");
    a.ok(json!({"op":"save","item":{"kind":"card","title":"旧卡","fields":[{"id":"expires","label":"","kind":"month","value":"2020-01"}]}}));
    let p = a.ok(json!({"op":"breach_prefixes"}));
    assert_eq!(p.as_array().unwrap().len(), 2);
    a.ok(json!({"op":"breach_apply","ranges":{"5BAA6":"1E4C9B93F3F0682250B6CF8331B7EE68FD8:3861493\r\n0018A45C4D1DEF81644B54AB7F969B88D65:1"}}));
    let r = a.ok(json!({"op":"watchtower"}));
    assert_eq!((&r["leaked"], &r["weak"]), (&json!([w]), &json!([w])));
    assert_eq!(r["reused"].as_array().unwrap().len(), 2);
    assert_eq!(r["expiring"].as_array().unwrap().len(), 1);
}

mod sockets {
    use super::*;
    use std::{io::{BufRead, BufReader, Read, Write}, os::unix::net::UnixStream, sync::Mutex};

    fn auto(d: &Dev, allow: bool) -> Arc<Mutex<Vec<Value>>> {
        let log = Arc::new(Mutex::new(vec![]));
        let (l, w) = (log.clone(), Arc::downgrade(&d.0));
        d.0.on_event(Some(Box::new(move |s| {
            let v: Value = serde_json::from_str(s).unwrap();
            if v["event"] == "approval" {
                w.upgrade().unwrap().call(&json!({"op":"approval","id":v["id"],"allow":allow}).to_string());
            }
            l.lock().unwrap().push(v);
        })));
        log
    }
    fn sock() -> String {
        format!("/tmp/kt-{}.sock", &uuid::Uuid::new_v4().simple().to_string()[..8])
    }

    #[test]
    fn browser_bridge() {
        let a = Dev::new("A");
        let id = a.login("GitHub", "https://github.com", "me", "hub-password");
        let log = auto(&a, true);
        let p = sock();
        a.ok(json!({"op":"serve_bridge","path":p}));
        let c = UnixStream::connect(&p).unwrap();
        let (mut w, mut r) = (c.try_clone().unwrap(), BufReader::new(c));
        let mut ask = |v: Value| -> Value {
            w.write_all(format!("{v}\n").as_bytes()).unwrap();
            let mut l = String::new();
            r.read_line(&mut l).unwrap();
            serde_json::from_str(&l).unwrap()
        };
        assert_eq!(ask(json!({"cmd":"list"}))["error"]["code"], "unpaired");
        ask(json!({"cmd":"pair_request"}));
        let code = log.lock().unwrap().iter().find(|v| v["event"] == "bridge_code").unwrap()["code"].clone();
        assert_eq!(ask(json!({"cmd":"pair_confirm","code":"x"}))["error"]["code"], "pair_code");
        let t = ask(json!({"cmd":"pair_confirm","code":code,"name":"Chrome"}))["ok"]["token"].clone();
        assert_eq!(ask(json!({"cmd":"match","token":t,"origin":"https://github.com"}))["ok"][0]["id"], json!(id));
        assert_eq!(ask(json!({"cmd":"fill","token":t,"item":id,"origin":"https://github.com"}))["ok"]["password"], "hub-password");
        assert_eq!(ask(json!({"cmd":"fill","token":t,"item":id,"origin":"https://github.com.evil.io"}))["error"]["code"], "origin");
        // 只有密码的条目：能存，只有亲手选才能填
        let bare = a.ok(json!({"op":"save","item":{"kind":"login","fields":[{"id":"password","label":"","kind":"secret","value":"only-a-password"}]}}));
        assert_eq!(ask(json!({"cmd":"fill","token":t,"item":bare,"origin":"https://x.com"}))["error"]["code"], "origin");
        assert_eq!(ask(json!({"cmd":"fill","token":t,"item":bare,"origin":"https://x.com","picked":true}))["ok"]["password"], "only-a-password");
        assert_eq!(ask(json!({"cmd":"fill","token":t,"item":id,"origin":"https://x.com","picked":true}))["error"]["code"], "origin");
        assert_eq!(ask(json!({"cmd":"match","token":t,"origin":"https://x.com"}))["ok"], json!([]));
        let o = "https://login.example.com";
        let reg = ask(json!({"cmd":"passkey_create","token":t,"origin":o,"rp_id":"example.com","rp_name":"E","user_handle":b64url(b"u"),"user_name":"n","challenge":"abc"}))["ok"].clone();
        let get = ask(json!({"cmd":"passkey_get","token":t,"origin":o,"rp_id":"example.com","credential_id":reg["credential_id"],"challenge":"def"}))["ok"].clone();
        let client = unb64url(get["client_data"].as_str().unwrap()).unwrap();
        assert!(String::from_utf8_lossy(&client).contains(r#""origin":"https://login.example.com""#));
        verify_passkey(&reg, &get, &sha256(&client), "example.com");
        assert_eq!(ask(json!({"cmd":"passkey_get","token":t,"origin":"https://evil.com","rp_id":"example.com","credential_id":reg["credential_id"]}))["error"]["code"], "origin");
        assert_eq!(ask(json!({"cmd":"passkey_create","token":t,"origin":o,"rp_id":"example.com","excluded":[reg["credential_id"]]}))["error"]["code"], "excluded");
        auto(&a, false);
        assert_eq!(ask(json!({"cmd":"passkey_get","token":t,"origin":o,"rp_id":"example.com","credential_id":reg["credential_id"]}))["error"]["code"], "denied");
        a.ok(json!({"op":"lock"}));
        assert_eq!(ask(json!({"cmd":"fill","token":t,"item":id,"origin":"https://github.com"}))["error"]["code"], "locked");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn ssh_keys_and_agent() {
        let a = Dev::new("A");
        let k = a.ok(json!({"op":"ssh_generate","alg":"ed25519","comment":"me@mac"}));
        assert!(field(&k, "public_key").starts_with("ssh-ed25519 ") && field(&k, "fingerprint").starts_with("SHA256:"));
        let back = a.ok(json!({"op":"ssh_import","pem":field(&k, "private_key"),"title":"t"}));
        assert_eq!(field(&back, "fingerprint"), field(&k, "fingerprint"));
        assert_eq!(a.fails(json!({"op":"ssh_import","pem":"garbage"})), "ssh");
        a.ok(json!({"op":"save","item":k}));
        auto(&a, true);
        let p = sock();
        a.ok(json!({"op":"serve_agent","path":p}));
        let mut c = UnixStream::connect(&p).unwrap();
        let mut ask = |m: Vec<u8>| {
            c.write_all(&keys_core::ssh::put(&m)).unwrap();
            let mut l = [0u8; 4];
            c.read_exact(&mut l).unwrap();
            let mut b = vec![0u8; u32::from_be_bytes(l) as usize];
            c.read_exact(&mut b).unwrap();
            b
        };
        let ids = ask(vec![11]);
        assert_eq!(&ids[..5], &[12, 0, 0, 0, 1]);
        let n = u32::from_be_bytes(ids[5..9].try_into().unwrap()) as usize;
        let blob = &ids[9..9 + n];
        let sig = ask([&[13u8][..], &keys_core::ssh::put(blob), &keys_core::ssh::put(b"payload"), &[0; 4]].concat());
        assert_eq!(sig[0], 14);
        let raw = &sig[sig.len() - 64..];
        let pk = ssh_key::PublicKey::from_openssh(&field(&k, "public_key")).unwrap();
        use rsa::signature::Verifier as _;
        pk.key_data().verify(b"payload", &ssh_key::Signature::new(ssh_key::Algorithm::Ed25519, raw.to_vec()).unwrap()).unwrap();
        auto(&a, false);
        assert_eq!(ask([&[13u8][..], &keys_core::ssh::put(blob), &keys_core::ssh::put(b"payload"), &[0; 4]].concat()), [5]);
        let _ = std::fs::remove_file(p);
    }
}

/// 需要一台 SMB 服务器：KEYS_SMB=smb://127.0.0.1:1445/share，账户 keys / test-only
#[test]
#[ignore]
fn smb_backup() {
    let url = std::env::var("KEYS_SMB").unwrap();
    let a = Dev::new("A");
    assert_eq!(a.ok(json!({"op":"smb_get"}))["url"], "");
    let set = |url: &str, pw: &str| json!({"op":"smb_set","url":url,"user":"keys","password":pw});
    assert_eq!(a.fails(set(&format!("{url}/x"), "wrong")), "smb");
    assert_eq!(a.fails(set("smb://127.0.0.1:9/share", "test-only")), "smb");
    assert_eq!(a.ok(json!({"op":"smb_get"}))["url"], ""); // 连不上就不保存
    let deep = format!("{url}/备份/Keys");
    a.ok(set(&deep, "test-only"));
    a.ok(set(&deep, "")); // 同一台服务器沿用密码
    assert_eq!(a.fails(set("smb://127.0.0.2:1445/share", "")), "smb");
    let got = a.ok(json!({"op":"smb_get"}));
    assert_eq!((got["url"].as_str().unwrap(), got.get("password")), (deep.as_str(), None));
    let data = a.ok(json!({"op":"backup"}));
    for i in 0..13 {
        a.ok(json!({"op":"smb_put","name":format!("Keys 2026-01-01 00{i:02} A.keysbackup"),"mine":" A.keysbackup","data":data}));
    }
    a.ok(json!({"op":"smb_put","name":"Keys 2026-01-01 0000 B.keysbackup","mine":" B.keysbackup","data":data}));
    a.ok(json!({"op":"smb_put","name":"Keys 2026-01-01 0012 A.keysbackup","mine":" A.keysbackup","data":data})); // 同名覆盖
    assert_eq!(a.fails(json!({"op":"smb_put","name":"../x A.keysbackup","mine":" A.keysbackup","data":data})), "format");
    a.ok(json!({"op":"smb_clear"}));
    assert_eq!(a.fails(json!({"op":"smb_put","name":"Keys A.keysbackup","mine":" A.keysbackup","data":data})), "smb");
}

fn edit(d: &Dev, id: &str, pw: &str) {
    let mut i = d.item(id);
    i["fields"][1]["value"] = json!(pw);
    d.ok(json!({"op":"save","item":i}));
}
fn conflict(d: &Dev, id: &str) -> bool {
    d.ok(json!({"op":"get","id":id}))["conflict"] == true
}

/// 一方连续改了很多次、中间历史已被清理：另一方落后的旧版本不能因此被误判为冲突
#[test]
fn long_history_is_not_a_conflict() {
    let (a, b) = paired();
    let id = a.login("S", "https://s.com", "u", "original-pw");
    talk(&a, &b, None, 9999).unwrap();
    for n in 0..30 { edit(&a, &id, &format!("password-{n}")); }
    talk(&a, &b, None, 9999).unwrap();
    assert_eq!(field(&b.item(&id), "password"), "password-29");
    assert!(!conflict(&a, &id));
    assert!(!conflict(&b, &id));
}

/// 时钟快的设备先改过主密码：之后在另一台设备上再改，必须以后改的为准
#[test]
fn later_password_change_wins_despite_clock_skew() {
    let (a, b) = paired();
    let s = keys_core::store::Store::open(&a.1).unwrap();
    let ahead = keys_core::store::now_ms() + 3_600_000;
    s.set_meta("clock", keys_core::store::stamp(ahead, 0, &s.device_id().unwrap()).as_bytes()).unwrap();
    a.ok(json!({"op":"change_password","old":PW,"new":"first change"}));
    talk(&a, &b, None, 9999).unwrap();
    b.ok(json!({"op":"change_password","old":"first change","new":"second change"}));
    talk(&a, &b, None, 9999).unwrap();
    for d in [&a, &b] {
        d.ok(json!({"op":"lock"}));
        d.ok(json!({"op":"unlock","password":"second change"}));
    }
}

/// 编辑窗口开着时同步进来另一处修改：保存后两份都要在
#[test]
fn edit_open_during_sync_is_a_conflict() {
    let (a, b) = paired();
    let id = a.login("S", "https://s.com", "u", "original-pw");
    talk(&a, &b, None, 9999).unwrap();
    let mut open = a.ok(json!({"op":"get","id":id}));
    edit(&b, &id, "edited-on-b");
    talk(&a, &b, None, 9999).unwrap();
    open["item"]["fields"][1]["value"] = json!("edited-on-a");
    a.ok(json!({"op":"save","item":open["item"]}));
    assert!(conflict(&a, &id));
    talk(&a, &b, None, 9999).unwrap();
    assert!(conflict(&b, &id));
    // 看过冲突后再保存，就算解决
    let seen = b.ok(json!({"op":"get","id":id}));
    b.ok(json!({"op":"save","item":seen["item"]}));
    talk(&a, &b, None, 9999).unwrap();
    assert!(!conflict(&a, &id) && !conflict(&b, &id));
}

/// 系统凭据交换送来的内容：密码、验证码、通行密钥，各自单独或混在一起
#[test]
fn exchange_import_keeps_codes_and_passkeys() {
    use p256::pkcs8::EncodePrivateKey;
    let url = |b: &[u8]| base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, b);
    let k = p256::SecretKey::random(&mut rand::rngs::OsRng);
    let pk = |id: &str, key: String| json!({"credential_id":url(id.as_bytes()),"rp_id":"s.com","rp_name":"S","user_handle":url(b"u"),"user_name":"me","user_display":"Me","private_key":key,"alg":-7,"created":1});
    let der = url(k.to_pkcs8_der().unwrap().as_bytes());
    let login = |f: Value, p: Value| json!({"kind":"login","title":"S","urls":["https://s.com"],"fields":f,"passkeys":p});
    let pw = json!([{"id":"username","kind":"text","value":"me"},{"id":"password","kind":"secret","value":"pw"}]);
    let otp = |s: &str| json!({"kind":"otp","title":"S","fields":[{"id":"otp","kind":"otp","value":s}]});
    let items = json!([
        login(pw.clone(), json!([])),
        login(pw.clone(), json!([pk("a", der.clone())])),
        login(json!([]), json!([pk("b", der.clone())])),
        login(json!([]), json!([pk("c", url(b"not a key at all, but long enough to try"))])),
        otp("JBSWY3DPEHPK3PXP"), otp("GEZDGNBVGY3TQOJQ"),
    ]);
    let d = Dev::new("A");
    let go = || d.ok(json!({"op":"import","format":"items","data":b64(items.to_string().as_bytes())}));
    // 坏的那个不影响其他的；名字相同但验证码或通行密钥不同的都要留下
    assert_eq!(go(), json!({"imported":5,"skipped":0,"bad_passkeys":1}));
    assert_eq!(go(), json!({"imported":0,"skipped":5,"bad_passkeys":1}));
    let again = json!([otp("otpauth://totp/S:me?secret=jbswy3dpehpk3pxp&issuer=S&period=30&digits=6&algorithm=sha1")]);
    assert_eq!(d.ok(json!({"op":"import","format":"items","data":b64(again.to_string().as_bytes())}))["skipped"], 1);
    let list = d.ok(json!({"op":"list"}));
    let all: Vec<Value> = list.as_array().unwrap().iter().map(|i| d.item(i["id"].as_str().unwrap())).collect();
    let keys: Vec<&Value> = all.iter().flat_map(|i| i["passkeys"].as_array().unwrap()).collect();
    assert_eq!(keys.len(), 2);
    assert!(keys.iter().all(|p| p["private_key"] == url(&k.to_bytes())));
}

#[test]
fn ssh_pkcs8_ed25519() {
    let d = Dev::blank();
    // RFC 8410 附录里的示例密钥
    let pem = "-----BEGIN PRIVATE KEY-----\nMC4CAQAwBQYDK2VwBCIEINTuctv5E1hK1bbY8fdp+K06/nwoy/HU++CXqI9EdVhC\n-----END PRIVATE KEY-----\n";
    let k = d.ok(json!({"op":"ssh_import","pem":pem,"title":"x"}));
    let public = field(&k, "public_key");
    let blob = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, public.split(' ').nth(1).unwrap()).unwrap();
    let want = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, "Gb9ECWmEzf6FQbrBZ9w7lshQhqowtrbLDFw4rXAxZuE=").unwrap();
    assert_eq!(&blob[blob.len() - 32..], &want[..]);
}

#[test]
fn combine_keeps_everything() {
    let d = Dev::new("A");
    let save = |i: Value| d.ok(json!({"op":"save","item":i})).as_str().unwrap().to_string();
    let pk = json!({"credential_id":"YQ","rp_id":"s.com","rp_name":"S","user_handle":"dQ","user_name":"me","user_display":"Me","private_key":"","alg":-7,"created":1});
    let login = save(json!({"kind":"login","title":"S","urls":["https://s.com"],"fields":[{"id":"username","label":"用户名","kind":"text","value":"me"},{"id":"password","label":"密码","kind":"secret","value":"pw"},{"id":"otp","label":"验证码","kind":"otp","value":""}]}));
    let code = save(json!({"kind":"otp","title":"S 码","notes":"备用码","fields":[{"id":"otp","label":"验证码","kind":"otp","value":"JBSWY3DPEHPK3PXP"},{"id":"username","label":"账户","kind":"text","value":"other"}]}));
    let key = save(json!({"kind":"login","title":"S key","passkeys":[pk]}));
    d.ok(json!({"op":"attach","id":code,"name":"a.txt","mime":"text/plain","data":b64(b"file")}));
    let mail = save(json!({"kind":"email","title":"m","registrations":[{"site":"S","item":code}]}));
    d.ok(json!({"op":"combine","into":login,"from":code}));
    d.ok(json!({"op":"combine","into":login,"from":key}));
    let i = d.item(&login);
    assert_eq!((i["kind"].as_str().unwrap(), field(&i, "username"), field(&i, "password"), field(&i, "otp")), ("login", "me".into(), "pw".into(), "JBSWY3DPEHPK3PXP".into()));
    // 用户名不同：两个都留着
    assert!(i["fields"].as_array().unwrap().iter().any(|f| f["value"] == "other" && f["label"] == "账户（S 码）"));
    assert_eq!((i["passkeys"].as_array().unwrap().len(), i["notes"].as_str().unwrap()), (1, "备用码"));
    assert_eq!(d.item(&mail)["registrations"][0]["item"], login.as_str());
    // 原条目彻底删除后，合并过来的附件仍在
    assert!(d.item(&code)["trashed"].is_number());
    d.ok(json!({"op":"purge","id":code}));
    assert_eq!(d.ok(json!({"op":"file","id":i["attachments"][0]["id"]})), b64(b"file"));
    // 只有通行密钥 + 验证码：算登录；两个单独的验证码合并后仍是验证码，两个密钥都在
    let (x, y) = (save(json!({"kind":"otp","title":"x","fields":[{"id":"otp","label":"验证码","kind":"otp","value":"JBSWY3DPEHPK3PXP"}]})), save(json!({"kind":"otp","title":"y","fields":[{"id":"otp","label":"验证码","kind":"otp","value":"GEZDGNBVGY3TQOJQ"}]})));
    d.ok(json!({"op":"combine","into":x,"from":y}));
    let i = d.item(&x);
    assert_eq!((i["kind"].as_str().unwrap(), i["fields"].as_array().unwrap().len()), ("otp", 2));
    assert_eq!(d.fails(json!({"op":"combine","into":x,"from":mail})), "kind");
    assert_eq!(d.fails(json!({"op":"combine","into":x,"from":x})), "kind");
}

#[test]
fn icons() {
    let (a, b) = paired();
    let id = a.login("Shop", "https://login.shop-zzz.co.uk/x", "me", "pw");
    let mut i = a.item(&id);
    i["icon"] = json!("cart.fill");
    i["color"] = json!("FF8800");
    a.ok(json!({"op":"save","item":i}));
    // 自选的图标和颜色会同步，也出现在列表里
    talk(&a, &b, None, 9999).unwrap();
    assert_eq!((b.item(&id)["icon"].as_str(), b.item(&id)["color"].as_str()), (Some("cart.fill"), Some("FF8800")));
    assert_eq!(b.ok(json!({"op":"list"})).as_array().unwrap().iter().find(|x| x["id"] == id.as_str()).unwrap()["icon"], "cart.fill");
    // 网站图标只在本机，磁盘上看不出是哪个网站
    let get = |d: &Dev, u: &str| d.ok(json!({"op":"icon_get","url":u}));
    let v = get(&a, "https://www.login.shop-zzz.co.uk");
    assert_eq!(v["hosts"], json!(["login.shop-zzz.co.uk", "www.shop-zzz.co.uk", "shop-zzz.co.uk"]));
    assert!(v["data"].is_null());
    a.ok(json!({"op":"icon_put","url":"https://login.shop-zzz.co.uk/other","data":b64(b"png-bytes-here")}));
    assert_eq!(get(&a, "login.shop-zzz.co.uk")["data"], b64(b"png-bytes-here"));
    talk(&a, &b, None, 9999).unwrap();
    assert!(get(&b, "login.shop-zzz.co.uk")["data"].is_null());
    for f in std::fs::read_dir(&a.1).unwrap().flatten().filter(|f| f.path().is_file()) {
        let raw = std::fs::read(f.path()).unwrap();
        for n in [&b"shop-zzz"[..], b"png-bytes-here"] { assert!(!raw.windows(n.len()).any(|w| w == n)); }
    }
    // 内网和没有域名的地址不联网
    for u in ["http://192.168.1.1", "nas", "https://nas.local", "http://localhost:3000", "ssh://x.com", "不是网址"] { assert_eq!(get(&a, u)["hosts"], json!([]), "{u}"); }
    a.ok(json!({"op":"lock"}));
    assert_eq!(a.fails(json!({"op":"icon_get","url":"shop-zzz.co.uk"})), "locked");
}

/// 换了身份的设备要重新配对，之后两边必须完全一致
fn rejoin(c: &Dev, b: &Dev) {
    assert_eq!(talk(c, b, None, 9999).unwrap_err(), "untrusted");
    assert_eq!(c.ok(json!({"op":"status"}))["rejoin"], true);
    let code = b.ok(json!({"op":"pair_begin"}))["code"].as_str().unwrap().to_string();
    talk(c, b, Some(&code), 9999).unwrap();
    talk(c, b, None, 9999).unwrap();
    talk(b, c, None, 9999).unwrap();
    assert_eq!(c.ok(json!({"op":"status"}))["rejoin"], false);
}
fn again(d: &Dev, dir: PathBuf, host: &str) -> Dev {
    d.ok(json!({"op":"lock"}));
    let c = Dev(Shared::open(&dir).unwrap(), dir);
    c.ok(json!({"op":"host","id":host}));
    c.ok(json!({"op":"unlock","password":PW}));
    c
}

/// 系统整机备份还原、时间机器：数据库回到旧状态，其他设备却已见过更新的序号
#[test]
fn rolled_back_database_loses_nothing() {
    // 标记文件：没被还原 / 不在备份里所以没了 / 也一起回到旧状态
    for case in 0..3 {
        let (a, b) = paired();
        let id = a.login("甲", "a.com", "u", "one");
        let gone = a.login("将被删除", "g.com", "u", "x");
        talk(&a, &b, None, 9999).unwrap();
        let (db, mark) = (a.1.join("vault.db"), a.1.join("device/identity"));
        let (old, old_mark) = (std::fs::read(&db).unwrap(), std::fs::read(&mark).unwrap());
        for pw in ["two", "three", "four"] { edit(&a, &id, pw); }
        a.ok(json!({"op":"purge","id":gone}));
        talk(&a, &b, None, 9999).unwrap();

        std::fs::write(&db, old).unwrap();
        match case { 1 => std::fs::remove_file(&mark).unwrap(), 2 => std::fs::write(&mark, old_mark).unwrap(), _ => {} }
        let c = again(&a, a.1.clone(), "");
        let fresh = c.login("还原后新记的", "n.com", "u", "keep-me");
        if case == 2 { assert_eq!(talk(&c, &b, None, 9999).unwrap_err(), "rejoin"); }
        rejoin(&c, &b);
        for d in [&c, &b] {
            assert_eq!(field(&d.item(&fresh), "password"), "keep-me");
            if case < 2 {
                assert_eq!(field(&d.item(&id), "password"), "four");
                assert_eq!(d.titles(), ["甲", "还原后新记的"], "已彻底删除的不能复活");
            }
        }
        assert_eq!(c.titles(), b.titles());
        // 被重新发布盖住的较新内容仍以冲突的形式留着
        if case == 2 { assert!(conflict(&b, &id) && conflict(&c, &id)); }
    }
}

/// 换机时整个目录原样搬过去，旧机器还在用：两台不能共用一个身份
#[test]
fn cloned_device_gets_its_own_identity() {
    let (a, b) = paired();
    let a = again(&a, a.1.clone(), "phone-1");
    a.login("原有", "o.com", "u", "o");
    talk(&a, &b, None, 9999).unwrap();
    let copy = std::env::temp_dir().join(format!("keys-test-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(copy.join("device")).unwrap();
    for f in ["vault.db", "device/identity"] { std::fs::copy(a.1.join(f), copy.join(f)).unwrap(); }
    let c = Dev(Shared::open(&copy).unwrap(), copy);
    c.ok(json!({"op":"host","id":"phone-2"}));
    c.ok(json!({"op":"unlock","password":PW}));
    a.login("旧机新记", "1.com", "u", "1");
    c.login("新机新记", "2.com", "u", "2");
    talk(&a, &b, None, 9999).unwrap();
    rejoin(&c, &b);
    talk(&a, &b, None, 9999).unwrap();
    talk(&a, &c, None, 9999).unwrap();
    for d in [&a, &b, &c] { assert_eq!(d.titles(), ["原有", "新机新记", "旧机新记"]); }
    // 平常的重新打开不受影响
    let a = again(&a, a.1.clone(), "phone-1");
    assert_eq!(a.ok(json!({"op":"status"}))["rejoin"], false);
    talk(&a, &b, None, 9999).unwrap();
}

/// 很旧的备份恢复后加入：不能把别人的新内容盖回去，也不能让彻底删除的复活
#[test]
fn stale_backup_never_wins() {
    let (a, b) = paired();
    let (id, gone) = (a.login("甲", "a.com", "u", "one"), a.login("将被删除", "g.com", "u", "x"));
    let data = a.ok(json!({"op":"backup"}));
    for pw in ["two", "three"] { edit(&a, &id, pw); }
    a.ok(json!({"op":"purge","id":gone}));
    talk(&a, &b, None, 9999).unwrap();
    let c = Dev::blank();
    c.ok(json!({"op":"restore","data":data,"secret":PW,"name":"C"}));
    let own = c.login("恢复后新记", "c.com", "u", "c");
    let code = b.ok(json!({"op":"pair_begin"}))["code"].as_str().unwrap().to_string();
    talk(&c, &b, Some(&code), 9999).unwrap();
    talk(&a, &b, None, 9999).unwrap();
    for d in [&a, &b, &c] {
        assert_eq!(field(&d.item(&id), "password"), "three");
        assert!(!conflict(d, &id));
        assert_eq!(field(&d.item(&own), "password"), "c");
        assert_eq!(d.titles().len(), 2);
    }
}

/// 同步在任意位置断开：不丢已有内容，重连后补齐
#[test]
fn cut_connections_heal() {
    for stop in [3usize, 6, 9, 12, 15, 20, 30, 45] {
        let (a, b) = paired();
        let id = a.login("甲", "a.com", "u", "a");
        a.ok(json!({"op":"attach","id":id,"name":"n","mime":"","data":b64(&vec![7u8; 90_000])}));
        b.login("乙", "b.com", "u", "b");
        let dial = a.ok(json!({"op":"session_dial"}));
        let s = [dial["session"].clone(), b.ok(json!({"op":"session_accept"}))];
        let mut inbox = [vec![], unb64(dial["step"]["send"].as_str().unwrap()).unwrap()];
        for i in 0..stop {
            let k = 1 - i % 2;
            let n = inbox[k].len().min(8000);
            let chunk: Vec<u8> = inbox[k].drain(..n).collect();
            let r = [&a, &b][k].raw(json!({"op":"session_feed","session":s[k],"data":b64(&chunk)}));
            if r.get("ok").is_none() { break; }
            inbox[1 - k].extend(unb64(r["ok"]["send"].as_str().unwrap()).unwrap());
        }
        assert!(a.titles().contains(&"甲".into()) && b.titles().contains(&"乙".into()));
        talk(&a, &b, None, 9999).unwrap();
        for d in [&a, &b] {
            assert_eq!(d.titles(), ["乙", "甲"]);
            let f = d.item(&id)["attachments"][0]["id"].clone();
            assert_eq!(unb64(d.ok(json!({"op":"file","id":f})).as_str().unwrap()).unwrap(), vec![7u8; 90_000]);
        }
    }
}

/// 每个类别不填名称都要有名字，而且名字里不能有密码、验证码或网址
#[test]
fn nothing_is_ever_nameless() {
    let a = Dev::new("A");
    let all = a.ok(json!({"op":"templates"}));
    let shown = |item: Value| {
        let id = a.ok(json!({"op":"save","item":item}));
        let l = a.ok(json!({"op":"list"}));
        let r = l.as_array().unwrap().iter().find(|i| i["id"] == id).unwrap().clone();
        assert_eq!(a.item(id.as_str().unwrap())["name"], r["title"]);
        (r["title"].as_str().unwrap().to_string(), r["subtitle"].as_str().unwrap().to_string())
    };
    for t in all.as_array().unwrap() {
        let fields = t["fields"].as_array().unwrap();
        // 全空、逐个只填一项、全部填上
        let empty = shown(json!({"kind":t["id"],"fields":fields}));
        assert_eq!(empty.0, t["name"].as_str().unwrap());
        for only in fields {
            let secret = only["kind"] == "secret" || only["kind"] == "otp";
            let v = if secret { "SECRET-VALUE-9" } else { "普通内容ABCD1234" };
            let mut f = only.clone();
            f["value"] = json!(v);
            let (name, sub) = shown(json!({"kind":t["id"],"title":"  ","fields":[f],"urls":["https://site.example/x"]}));
            assert!(!name.trim().is_empty(), "{t} {only}");
            assert!(!name.contains("SECRET") && !sub.contains("SECRET") && !name.contains("site.example"), "{name} / {sub}");
            assert_ne!(name, sub);
        }
    }
    let bank = |f: Value| shown(json!({"kind":"bank","fields":f})).0;
    assert_eq!(bank(json!([{"id":"bank","label":"","kind":"text","value":"招商银行"},{"id":"branch","label":"","kind":"text","value":"深圳分行"}])), "招商银行");
    assert_eq!(bank(json!([{"id":"branch","label":"","kind":"text","value":"深圳分行"}])), "深圳分行");
    // 旧版本自动存的「类别 + 日期」不算名称；自己起的名字原样保留
    assert_eq!(shown(json!({"kind":"bank","title":"银行账户 12月23日","fields":[{"id":"bank","label":"","kind":"text","value":"工商银行"}]})).0, "工商银行");
    assert_eq!(shown(json!({"kind":"login","title":"github.com","fields":[]})).0, "github.com");
    let only_site = shown(json!({"kind":"login","fields":[],"urls":["https://github.com/login"]}));
    assert_eq!(only_site, ("登录".to_string(), "github.com".to_string()));
}
