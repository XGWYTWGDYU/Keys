import Foundation

struct Status: Codable, Equatable {
    var state: String
    var vault_id: String?
    var device_id: String?
    var recovery: Bool?
    /// 从旧副本还原或搬到新机器后换了身份，要重新配对才能同步
    var rejoin: Bool?
}

/// 锁定时没写完的编辑
struct Draft: Codable, Identifiable {
    struct File: Codable { var name: String, mime: String, data: Data }
    var id = UUID()
    var item: Item
    var isNew: Bool
    var files: [File]
}

struct Item: Codable, Identifiable, Equatable {
    var id = ""
    /// 核心给出的显示名称：没起名时取自内容
    var name: String?
    var label: String { name ?? title }
    var kind = "login"
    var title = ""
    /// 自选图标与颜色（RRGGBB），空为自动
    var icon: String? = nil
    var color: String? = nil
    var favorite: Bool? = nil
    var trashed: UInt64? = nil
    var tags: [String] = []
    var urls: [String] = []
    var fields: [Field] = []
    var notes = ""
    var passkeys: [Passkey] = []
    var attachments: [Attachment] = []
    var password_history: [OldPassword] = []
    var registrations: [Registration]? = nil
    var created: UInt64 = 0
    var updated: UInt64 = 0
    /// 读出时看到的叶子修订，原样存回；期间别处的修改才能被认出是冲突
    var base: [String]? = nil

    func value(_ id: String) -> String { fields.first { $0.id == id }?.value ?? "" }
    var regs: [Registration] {
        get { registrations ?? [] }
        set { registrations = newValue }
    }
}

struct Field: Codable, Identifiable, Equatable {
    var id = ""
    var section = ""
    var label = ""
    var kind = "text"
    var value = ""
    var secret: Bool { kind == "secret" }
}
struct Passkey: Codable, Equatable, Identifiable {
    var credential_id: String
    var rp_id: String
    var rp_name: String
    var user_handle: String
    var user_name: String
    var user_display: String
    var private_key: String
    /// COSE 算法：-48…-50 为 ML-DSA（后量子），-7 为 ES256
    var alg: Int32 = -7
    var created: UInt64
    var id: String { credential_id }
    var postQuantum: Bool { (-50 ... -48).contains(alg) }
}
struct Attachment: Codable, Equatable, Identifiable {
    var id: String, name: String, mime: String, size: UInt64
}
struct OldPassword: Codable, Equatable { var value: String, at: UInt64 }

struct Registration: Codable, Equatable, Identifiable {
    var id = ""
    var site = ""
    var url = ""
    var note = ""
    var item: String? = nil
    var passkey: String? = nil
    var added: UInt64 = 0
}
struct Suggestion: Codable, Identifiable {
    var item: String, site: String, url: String, passkey: String
    var id: String { item }
    var registration: Registration { .init(site: site, url: url, item: item, passkey: passkey.isEmpty ? nil : passkey) }
}

struct Summary: Codable, Identifiable, Equatable, Hashable {
    var id: String, kind: String, title: String, subtitle: String
    var icon: String?, color: String?
    var favorite: Bool
    var trashed: UInt64?
    var tags: [String]
    var url: String?
    var updated: UInt64, created: UInt64
    var otp: Bool, passkey: Bool, conflict: Bool
    var search: String
}
struct Template: Codable, Identifiable {
    struct F: Codable { var id: String, label: String, kind: String }
    var id: String, name: String, icon: String
    var fields: [F]
}
struct Device: Codable, Identifiable { var id: String, name: String, platform: String?, me: Bool, added: UInt64 }
struct Loaded: Codable { var item: Item, conflict: Bool }
struct Totp: Codable, Equatable { var code: String, next: String, period: Int, left: Int }
struct Revision: Codable, Identifiable {
    var rev: String, device: String, at: UInt64, item: Item
    var id: String { rev }
}
struct Strength: Codable, Equatable {
    var password: String?
    var score: Int
    var guesses: Double
}
struct Named: Codable, Identifiable { var id: String, title: String }
struct Imported: Codable {
    var imported: Int, skipped: Int
    var bad_passkeys: Int? = nil
    var text: String {
        "导入 \(imported) 条" + (skipped > 0 ? "，跳过重复 \(skipped) 条" : "") + ((bad_passkeys ?? 0) > 0 ? "，\(bad_passkeys!) 个通行密钥无法识别" : "")
    }
}
struct PairOffer: Codable, Equatable { var code: String, expires: UInt64, uri: String }
struct BackupInfo: Codable { var created: UInt64, device: String, items: Int, recovery: Bool }
struct ExportInfo: Codable { var created: UInt64, items: Int, passkeys: Int }

struct Watchtower: Codable, Equatable {
    var score: Int, total: Int
    var breach_checked: UInt64?
    var leaked: [String], reused: [String], weak: [String], expiring: [String]
}

struct Identity: Codable {
    struct PK: Codable { var credential_id: String, rp_id: String, user_name: String, user_handle: String }
    var id: String, username: String, urls: [String], title: String
    var password: Bool, otp: Bool
    var passkeys: [PK]
}

extension UInt64 {
    var date: Date { Date(timeIntervalSince1970: Double(self) / 1000) }
}
func siteHost(_ s: String) -> String {
    let u = URL(string: s.contains("://") ? s : "https://\(s)")
    return (u?.host() ?? s).replacingOccurrences(of: "www.", with: "", options: .anchored)
}

extension Summary {
    /// 「验证码」「通行密钥」按有没有来分，不管它是单独的还是和密码放在一起
    func isIn(_ category: String) -> Bool {
        switch category {
        case "otp": otp
        case "passkey": passkey
        default: kind == category
        }
    }
    var combinable: Bool { ["login", "password", "otp"].contains(kind) }
}
