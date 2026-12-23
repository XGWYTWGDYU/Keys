//! 把两条合成一条：密码、验证码、通行密钥可以各自单独成条，也可以放在一起。
use crate::{error::*, model::*, vault::Core};

const KINDS: [&str; 3] = ["login", "password", "otp"];

/// 有密码或通行密钥、又不是单纯一个密码的，都算登录
pub fn natural_kind(i: &Item) -> &'static str {
    match (i.field("password").is_some(), !i.passkeys.is_empty(), i.otp().is_some()) {
        (false, false, true) => "otp",
        (true, false, false) if i.kind == "password" && i.field("username").is_none() && i.urls.is_empty() => "password",
        _ => "login",
    }
}

impl Core {
    /// `from` 并入 `into`，然后移到废纸篓。两边都有而内容不同的，一个也不丢
    pub fn combine(&mut self, into: &str, from: &str) -> Result<()> {
        let (mut a, b) = (self.get(into)?.clone(), self.get(from)?.clone());
        if into == from || !a.active() || !b.active() || [&a, &b].iter().any(|i| !KINDS.contains(&i.kind.as_str())) {
            return err("kind", "只能合并登录、密码和验证码");
        }
        let same = |x: &Field, y: &Field| {
            let id = |f: &Field| crate::totp::Totp::parse(&f.value).map(|t| t.identity()).ok();
            x.value == y.value || (x.kind == "otp" && y.kind == "otp" && id(x).is_some() && id(x) == id(y))
        };
        for f in b.fields.iter().filter(|f| !f.value.is_empty()) {
            if a.fields.iter().any(|x| x.kind == f.kind && x.label == f.label && same(x, f)) || a.fields.iter().any(|x| x.id == f.id && same(x, f)) || (f.kind == "otp" && a.fields.iter().any(|x| x.kind == "otp" && same(x, f))) {
                continue;
            }
            // 验证码的字段编号可能不是 otp（手动添加的），所以空位按类型找
            let slot = a.fields.iter_mut().find(|x| x.value.is_empty() && (x.id == f.id || (x.kind == "otp" && f.kind == "otp")));
            if let Some(x) = slot {
                x.value = f.value.clone();
            } else if a.fields.iter().any(|x| x.id == f.id) {
                let label = format!("{}（{}）", f.label, b.name());
                a.fields.push(Field { id: String::new(), label, ..f.clone() });
            } else {
                a.fields.push(f.clone());
            }
        }
        for u in &b.urls { if !a.urls.contains(u) { a.urls.push(u.clone()) } }
        for t in &b.tags { if !a.tags.contains(t) { a.tags.push(t.clone()) } }
        for p in &b.passkeys { if !a.passkeys.iter().any(|x| x.credential_id == p.credential_id) { a.passkeys.push(p.clone()) } }
        if !b.notes.is_empty() && a.notes != b.notes {
            a.notes = if a.notes.is_empty() { b.notes.clone() } else { format!("{}\n\n{}", a.notes, b.notes) };
        }
        a.password_history.extend(b.password_history.iter().cloned());
        a.password_history.sort_by(|x, y| y.at.cmp(&x.at));
        a.favorite |= b.favorite;
        if a.icon.is_empty() && a.color.is_empty() { (a.icon, a.color) = (b.icon.clone(), b.color.clone()) }
        if a.title.is_empty() { a.title = b.title.clone() }
        a.kind = natural_kind(&a).into();
        // 登录的几个标准字段排在前面，名称统一
        let standard = [("username", "用户名"), ("password", "密码"), ("otp", "验证码")];
        for f in &mut a.fields { if let Some(s) = standard.iter().find(|s| s.0 == f.id && a.kind == "login") { f.label = s.1.into() } }
        a.fields.sort_by_key(|f| standard.iter().position(|s| s.0 == f.id).unwrap_or(standard.len()));

        // 附件按条目加密，要重新存一份；还没同步过来的会在这里报错，此时什么都没改
        let files = b.attachments.iter().map(|f| Ok((f, self.read_file(&f.id)?))).collect::<Result<Vec<_>>>()?;
        self.save(a)?;
        for (f, d) in files { self.attach_file(into, &f.name, &f.mime, &d)?; }
        let mails: Vec<Item> = self.items()?.filter(|i| i.registrations.iter().any(|r| r.item == from)).cloned().collect();
        for mut m in mails {
            for r in m.registrations.iter_mut().filter(|r| r.item == from) { r.item = into.into() }
            self.save(m)?;
        }
        let mut b = b;
        b.trashed = Some(crate::store::now_ms());
        b.favorite = false;
        self.save(b)?;
        Ok(())
    }
}
