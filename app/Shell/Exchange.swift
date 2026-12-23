import AuthenticationServices

/// 系统凭据交换（FIDO CXF）：与苹果「密码」及其他密码管理器互相迁移，通行密钥也能带走。
@available(iOS 26, macOS 26, *)
enum Exchange {
    static func items(from d: ASExportedCredentialData) -> [Item] {
        d.accounts.flatMap(\.items).map { src in
            var i = Item()
            i.title = src.title
            i.favorite = src.favorite ? true : nil
            i.tags = src.tags
            i.urls = src.scope?.urls.map(\.absoluteString) ?? []
            i.created = UInt64(max(0, src.created?.timeIntervalSince1970 ?? 0) * 1000)
            var kind: String?, codeUser = ""
            func add(_ id: String, _ label: String, _ k: String, _ f: ASImportableEditableField?) {
                if let v = f?.value, !v.isEmpty { i.fields.append(.init(id: id, label: label, kind: k, value: v)) }
            }
            for c in src.credentials {
                switch c {
                case .basicAuthentication(let b):
                    kind = "login"
                    add("username", "用户名", "text", b.userName)
                    add("password", "密码", "secret", b.password)
                case .passkey(let p):
                    kind = "login"
                    i.passkeys.append(.init(credential_id: p.credentialID.b64url, rp_id: p.relyingPartyIdentifier, rp_name: src.title, user_handle: p.userHandle.b64url,
                                            user_name: p.userName, user_display: p.userDisplayName, private_key: p.key.b64url, created: i.created))
                    if i.urls.isEmpty { i.urls = ["https://\(p.relyingPartyIdentifier)"] }
                case .totp(let t):
                    var u = URLComponents()
                    u.scheme = "otpauth"; u.host = "totp"; u.path = "/" + (t.issuer ?? src.title) + (t.userName.map { ":" + $0 } ?? "")
                    u.queryItems = [.init(name: "secret", value: base32(t.secret)), .init(name: "period", value: "\(t.period)"), .init(name: "digits", value: "\(t.digits)"), .init(name: "algorithm", value: t.algorithm.rawValue.uppercased()), .init(name: "issuer", value: t.issuer ?? src.title)]
                    if let n = t.userName { codeUser = n }
                    i.fields.append(.init(id: "otp", label: "验证码", kind: "otp", value: u.string ?? ""))
                case .creditCard(let k):
                    kind = "card"
                    add("holder", "持卡人", "text", k.fullName); add("number", "卡号", "number", k.number); add("expires", "有效期", "month", k.expiryDate)
                    add("cvv", "安全码", "secret", k.verificationNumber); add("pin", "取款密码", "secret", k.pin); add("network", "卡组织", "text", k.cardType)
                case .note(let n): i.notes += (i.notes.isEmpty ? "" : "\n") + n.content.value
                case .wifi(let w):
                    kind = "wifi"
                    add("ssid", "网络名称", "text", w.ssid); add("password", "密码", "secret", w.passphrase); add("security", "安全性", "text", w.networkSecurityType)
                case .apiKey(let a):
                    kind = "api"
                    add("username", "名称", "text", a.userName); add("password", "密钥", "secret", a.key); add("host", "主机", "text", a.url); add("expires", "到期", "date", a.expiryDate)
                case .passport(let p):
                    kind = "passport"
                    add("name", "姓名", "text", p.fullName); add("number", "护照号", "text", p.passportNumber); add("country", "签发国家/地区", "text", p.issuingCountry)
                    add("birthday", "出生日期", "date", p.birthDate); add("expires", "有效期至", "date", p.expiryDate)
                case .driversLicense(let l):
                    kind = "license"
                    add("name", "姓名", "text", l.fullName); add("number", "证号", "text", l.licenseNumber); add("class", "准驾车型", "text", l.licenseClass); add("expires", "有效期至", "date", l.expiryDate)
                case .generatedPassword(let g):
                    let taken = !i.value("password").isEmpty
                    i.fields.append(.init(id: taken ? "" : "password", label: taken ? "生成的密码" : "密码", kind: "secret", value: g.password))
                case .sshKey(let k):
                    // 交换格式给的是 PKCS#8，核心负责转成 OpenSSH；转不了的原样留下，不丢
                    kind = "ssh"
                    let pem = "-----BEGIN PRIVATE KEY-----\n\(k.privateKey.base64EncodedString(options: .lineLength64Characters).replacingOccurrences(of: "\r", with: ""))\n-----END PRIVATE KEY-----\n"
                    if let s: Item = try? KeysCore.shared.callSync("ssh_import", ["pem": pem, "title": src.title]) { i.fields += s.fields }
                    else { i.fields.append(.init(id: "private_key", label: "私钥", kind: "secret", value: pem)) }
                case .identityDocument(let d):
                    kind = "idcard"
                    add("name", "姓名", "text", d.fullName); add("number", "号码", "number", d.documentNumber ?? d.identificationNumber)
                    add("issued", "签发日期", "date", d.issueDate); add("expires", "有效期至", "date", d.expiryDate)
                case .personName(let n):
                    kind = kind ?? "identity"
                    let name = [n.surname, n.given, n.given2].compactMap { $0?.value }.joined(separator: " ")
                    if !name.isEmpty { i.fields.append(.init(id: "name", label: "姓名", kind: "text", value: name)) }
                case .address(let a):
                    kind = kind ?? "identity"
                    add("address", "地址", "multiline", a.streetAddress); add("city", "城市", "text", a.city); add("postcode", "邮编", "text", a.postalCode)
                    add("country", "国家/地区", "text", a.country); add("phone", "电话", "phone", a.telephone)
                case .customFields(let c):
                    for f in c.fields where !f.value.isEmpty {
                        i.fields.append(.init(section: c.label ?? "", label: f.label ?? "字段", kind: f.fieldType == .concealedString ? "secret" : "text", value: f.value))
                    }
                default: break
                }
            }
            // 只有验证码、没有密码和通行密钥的，单独成一类
            let onlyCode = !i.fields.isEmpty && i.fields.allSatisfy { $0.kind == "otp" }
            i.kind = kind ?? (onlyCode ? "otp" : i.fields.isEmpty ? "note" : "login")
            if !codeUser.isEmpty, i.value("username").isEmpty { i.fields.append(.init(id: "username", label: i.kind == "otp" ? "账户" : "用户名", kind: "text", value: codeUser)) }
            return i
        }
    }

    private static func base32(_ d: Data) -> String {
        let a = Array("ABCDEFGHIJKLMNOPQRSTUVWXYZ234567")
        var out = "", acc = 0, bits = 0
        for b in d {
            acc = (acc << 8 | Int(b)) & 0xffff; bits += 8
            while bits >= 5 { bits -= 5; out.append(a[acc >> bits & 31]) }
        }
        if bits > 0 { out.append(a[acc << (5 - bits) & 31]) }
        return out
    }
}
