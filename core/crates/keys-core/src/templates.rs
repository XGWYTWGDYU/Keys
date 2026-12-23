//! 条目类别。iOS、macOS 与扩展共用同一份定义。
use serde_json::{json, Value};

/// 类别的显示名
pub fn name(kind: &str) -> String {
    static NAMES: std::sync::OnceLock<std::collections::HashMap<String, String>> = std::sync::OnceLock::new();
    let all = NAMES.get_or_init(|| all().as_array().into_iter().flatten().map(|t| (t["id"].as_str().unwrap_or("").into(), t["name"].as_str().unwrap_or("").into())).collect());
    all.get(kind).cloned().unwrap_or_else(|| "条目".into())
}

pub fn all() -> Value {
    let f = |id: &str, label: &str, kind: &str| json!({"id": id, "label": label, "kind": kind});
    let t = |id: &str, name: &str, icon: &str, fields: Vec<Value>| json!({"id": id, "name": name, "icon": icon, "fields": fields});
    json!([
        t("login", "登录", "globe", vec![f("username","用户名","text"), f("password","密码","secret"), f("otp","验证码","otp")]),
        t("otp", "验证码", "timer", vec![f("otp","验证码","otp"), f("username","账户","text")]),
        t("card", "银行卡", "creditcard", vec![f("holder","持卡人","text"), f("number","卡号","number"), f("expires","有效期","month"), f("cvv","安全码","secret"), f("pin","取款密码","secret"), f("bank","发卡行","text"), f("network","卡组织","text"), f("phone","客服电话","phone")]),
        t("email", "邮箱", "envelope", vec![f("username","邮箱地址","email"), f("password","密码","secret"), f("imap","收件服务器","text"), f("smtp","发件服务器","text")]),
        t("ssh", "SSH 密钥", "terminal", vec![f("key_type","类型","text"), f("fingerprint","指纹","text"), f("public_key","公钥","multiline"), f("private_key","私钥","secret")]),
        t("note", "安全笔记", "note.text", vec![]),
        t("identity", "身份", "person.text.rectangle", vec![f("name","姓名","text"), f("email","邮箱","email"), f("phone","电话","phone"), f("birthday","生日","date"), f("company","公司","text"), f("address","地址","multiline"), f("city","城市","text"), f("postcode","邮编","text"), f("country","国家/地区","text")]),
        t("password", "密码", "key.horizontal", vec![f("password","密码","secret")]),
        t("bank", "银行账户", "building.columns", vec![f("bank","银行","text"), f("holder","户名","text"), f("account","账号","number"), f("branch","开户行","text"), f("swift","SWIFT","text"), f("iban","IBAN","text"), f("pin","取款密码","secret"), f("phone","客服电话","phone")]),
        t("api", "API 凭据", "curlybraces", vec![f("username","名称","text"), f("password","密钥","secret"), f("host","主机","text"), f("expires","到期","date")]),
        t("server", "服务器", "server.rack", vec![f("host","地址","text"), f("username","用户名","text"), f("password","密码","secret"), f("port","端口","text"), f("console","控制台","url")]),
        t("database", "数据库", "cylinder.split.1x2", vec![f("type","类型","text"), f("host","地址","text"), f("port","端口","text"), f("database","库名","text"), f("username","用户名","text"), f("password","密码","secret")]),
        t("wifi", "Wi-Fi", "wifi", vec![f("ssid","网络名称","text"), f("password","密码","secret"), f("security","安全性","text"), f("admin_password","管理密码","secret")]),
        t("document", "文件", "doc", vec![]),
        t("passport", "护照", "book.closed", vec![f("name","姓名","text"), f("number","护照号","text"), f("country","签发国家/地区","text"), f("birthday","出生日期","date"), f("issued","签发日期","date"), f("expires","有效期至","date")]),
        t("idcard", "身份证", "person.crop.rectangle", vec![f("name","姓名","text"), f("number","号码","number"), f("address","住址","multiline"), f("issued","签发日期","date"), f("expires","有效期至","date")]),
        t("license", "驾驶证", "car", vec![f("name","姓名","text"), f("number","证号","text"), f("class","准驾车型","text"), f("expires","有效期至","date")]),
        t("software", "软件许可", "shippingbox", vec![f("version","版本","text"), f("password","许可证","secret"), f("licensed_to","授权给","text"), f("email","注册邮箱","email"), f("expires","到期","date")]),
        t("crypto", "加密钱包", "bitcoinsign.circle", vec![f("phrase","助记词","secret"), f("password","密码","secret"), f("address","钱包地址","text")]),
        t("membership", "会员卡", "star.circle", vec![f("group","机构","text"), f("name","会员姓名","text"), f("number","会员号","text"), f("pin","密码","secret"), f("expires","有效期","month")]),
        t("medical", "医疗记录", "cross.case", vec![f("date","日期","date"), f("location","医院","text"), f("doctor","医生","text"), f("reason","就诊原因","text"), f("medication","用药","multiline")])
    ])
}
