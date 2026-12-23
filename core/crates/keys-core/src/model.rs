use serde::{Deserialize, Serialize};
use serde_json::Value;
use zeroize::Zeroize;

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Item {
    pub id: String,
    /// login / card / ssh …；以下划线开头的是内部记录（设备名册）
    pub kind: String,
    pub title: String,
    /// 自选图标（SF Symbols 名称，或 letter 表示首字母）；空为自动
    #[serde(skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// 自选颜色 RRGGBB；空为自动
    #[serde(skip_serializing_if = "String::is_empty")]
    pub color: String,
    #[serde(skip_serializing_if = "is_false")]
    pub favorite: bool,
    /// 毫秒时间戳；非空表示在废纸篓
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trashed: Option<u64>,
    pub tags: Vec<String>,
    pub urls: Vec<String>,
    pub fields: Vec<Field>,
    pub notes: String,
    pub passkeys: Vec<Passkey>,
    pub attachments: Vec<Attachment>,
    pub password_history: Vec<OldPassword>,
    /// 仅「邮箱」类别：用这个邮箱注册过的网站
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub registrations: Vec<Registration>,
    pub created: u64,
    pub updated: u64,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub data: Value,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Field {
    pub id: String,
    pub section: String,
    pub label: String,
    /// text secret email phone url date month number multiline otp
    pub kind: String,
    pub value: String,
}
impl Field {
    pub fn new(id: &str, label: &str, kind: &str, value: &str) -> Self {
        Field { id: id.into(), section: String::new(), label: label.into(), kind: kind.into(), value: value.into() }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Passkey {
    pub credential_id: String, // base64url
    pub rp_id: String,
    pub rp_name: String,
    pub user_handle: String, // base64url
    pub user_name: String,
    pub user_display: String,
    pub private_key: String, // 32 字节，base64url：ML-DSA 种子，或 ES256 标量
    /// COSE 算法编号。早于这个字段的都是 ES256
    #[serde(default = "es256")]
    pub alg: i32,
    pub created: u64,
}

fn es256() -> i32 { -7 }

/// 一条注册记录。可以关联库里的条目（甚至具体到某个通行密钥），也可以只是一条文字记录。
/// `site` 始终保留一份文字，关联的条目被删掉后记录仍然可读。
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Registration {
    pub id: String,
    pub site: String,
    pub url: String,
    pub note: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub item: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub passkey: String,
    pub added: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Attachment {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub size: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct OldPassword {
    pub value: String,
    pub at: u64,
}

impl Item {
    pub fn field(&self, id: &str) -> Option<&str> {
        self.fields.iter().find(|f| f.id == id && !f.value.is_empty()).map(|f| f.value.as_str())
    }
    pub fn set_field(&mut self, id: &str, label: &str, kind: &str, value: &str) {
        match self.fields.iter_mut().find(|f| f.id == id) {
            Some(f) => f.value = value.into(),
            None => self.fields.push(Field::new(id, label, kind, value)),
        }
    }
    pub fn hidden(&self) -> bool {
        self.kind.starts_with('_')
    }
    pub fn active(&self) -> bool {
        !self.hidden() && self.trashed.is_none()
    }
    pub fn username(&self) -> &str {
        self.field("username").or_else(|| self.passkeys.first().map(|p| p.user_name.as_str())).unwrap_or("")
    }
    pub fn otp(&self) -> Option<&str> {
        self.fields.iter().find(|f| f.kind == "otp" && !f.value.is_empty()).map(|f| f.value.as_str())
    }
    /// 显示用的名称：没起名时从内容里取一个认得出的，所有界面都用它。
    /// 不用密码、验证码、网址这类内容；实在没有就用类别名，网址会显示在第二行
    pub fn name(&self) -> String {
        let kind = crate::templates::name(&self.kind);
        let t = self.title.trim();
        // 旧版本会自动存成「银行账户 12月23日」，不算起过名
        let auto = t.split_once(' ').is_some_and(|(k, d)| (k == kind || k == "密码") && d.strip_suffix('日').and_then(|d| d.split_once('月')).is_some_and(|(m, d)| m.parse::<u8>().is_ok() && d.parse::<u8>().is_ok()));
        if !t.is_empty() && !auto {
            return t.into();
        }
        let first = |ids: &[&str]| ids.iter().find_map(|id| self.field(id).map(str::trim).filter(|v| !v.is_empty()).map(String::from));
        let tail = |id: &str| {
            let d: Vec<char> = self.field(id).unwrap_or("").chars().filter(|c| c.is_ascii_alphanumeric()).collect();
            (d.len() >= 8).then(|| format!("{kind} {}", d[d.len() - 4..].iter().collect::<String>()))
        };
        let own = match self.kind.as_str() {
            "bank" => first(&["bank", "branch"]).or_else(|| tail("account")).or_else(|| tail("iban")).or_else(|| first(&["holder", "swift"])),
            "card" => first(&["bank"]).or_else(|| tail("number")).or_else(|| first(&["network", "holder"])),
            "passport" | "idcard" | "license" => first(&["name"]).map(|n| format!("{n}的{kind}")).or_else(|| first(&["country", "class"])),
            "identity" => first(&["name", "company", "email", "phone", "city", "address"]),
            "wifi" => first(&["ssid"]),
            "server" => first(&["host", "username"]),
            "database" => first(&["database", "host", "type", "username"]),
            "api" => first(&["username", "host"]),
            "software" => first(&["licensed_to", "email", "version"]),
            "membership" => first(&["group", "name"]).or_else(|| tail("number")),
            "medical" => first(&["location", "reason", "doctor", "date"]),
            "crypto" => tail("address"),
            "document" => self.attachments.first().map(|a| a.name.clone()),
            _ => None,
        };
        own.or_else(|| Some(self.username().trim().to_string()).filter(|u| !u.is_empty()))
            .or_else(|| self.passkeys.first().map(|p| p.rp_name.clone()).filter(|n| !n.is_empty()))
            // 自己加的字段
            .or_else(|| self.fields.iter().find(|f| ["text", "email", "phone"].contains(&f.kind.as_str()) && !["fingerprint", "key_type"].contains(&f.id.as_str()) && !f.value.trim().is_empty()).map(|f| f.value.trim().into()))
            .or_else(|| self.attachments.first().map(|a| a.name.clone()))
            .map(|s| s.lines().next().unwrap_or("").chars().take(60).collect::<String>())
            .filter(|s| !s.is_empty())
            .unwrap_or(kind)
    }
    /// 列表第二行：绝不包含敏感值，也不重复名称
    pub fn subtitle(&self) -> String {
        let name = self.name();
        let s = self.second_line();
        if !s.is_empty() && s != name {
            return s;
        }
        if self.kind == "note" {
            return String::new();
        }
        let host = self.urls.iter().find(|u| !u.trim().is_empty()).map(|u| crate::matching::host(u).unwrap_or_else(|| u.clone())).filter(|h| *h != name);
        host.unwrap_or_else(|| Some(crate::templates::name(&self.kind)).filter(|k| *k != name).unwrap_or_default())
    }
    fn second_line(&self) -> String {
        let f = |id: &str| self.field(id).unwrap_or("").to_string();
        let tail = |s: String| {
            let d: Vec<char> = s.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
            if d.len() >= 8 { format!("•••• {}", d[d.len() - 4..].iter().collect::<String>()) } else { String::new() }
        };
        let s = match self.kind.as_str() {
            "card" => tail(f("number")),
            "bank" => { let t = tail(f("account")); if t.is_empty() { f("bank") } else { t } }
            "ssh" => f("fingerprint"),
            "identity" => f("name"),
            "wifi" => f("ssid"),
            "server" | "database" => f("host"),
            "passport" | "license" | "idcard" => f("name"),
            "document" => self.attachments.first().map(|a| a.name.clone()).unwrap_or_default(),
            "email" => format!("{} 个注册记录", self.registrations.len()),
            // 笔记正文可能就是秘密本身，不在列表里露出来
            "note" => String::new(),
            _ => self.username().to_string(),
        };
        if s.is_empty() && self.kind != "note" { self.username().to_string() } else { s }
    }
}

impl Item {
    /// 抹掉内存里的明文
    pub fn wipe(&mut self) {
        for f in &mut self.fields {
            f.value.zeroize();
        }
        for p in &mut self.passkeys {
            p.private_key.zeroize();
        }
        for p in &mut self.password_history {
            p.value.zeroize();
        }
        self.notes.zeroize();
    }
}
