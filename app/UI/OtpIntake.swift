import SwiftUI

/// otpauth:// 链接：网站上的「设置验证码」按钮，或相机扫到的二维码
struct OtpLink: Identifiable, Equatable {
    var url: String, issuer: String, account: String
    var id: String { url }
    init?(_ s: String) {
        let s = s.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let c = URLComponents(string: s), c.scheme?.lowercased() == "otpauth" else { return nil }
        let label = c.path.drop { $0 == "/" }.split(separator: ":", maxSplits: 1).map { $0.trimmingCharacters(in: .whitespaces) }
        url = s
        issuer = c.queryItems?.first { $0.name.lowercased() == "issuer" }?.value ?? (label.count > 1 ? label[0] : "")
        account = label.last ?? ""
        if account == issuer { account = "" }
    }
}

/// 收到链接后，由用户决定放进哪个登录，或单独存一条
struct OtpIntake: View {
    var link: OtpLink
    @EnvironmentObject var app: AppState
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    @State private var replacing: Summary?
    @State private var saving = false

    /// 只有通行密钥的条目也是 login
    private static let hosts = ["login", "password"]
    private var logins: [Summary] { app.visible.filter { Self.hosts.contains($0.kind) && (query.isEmpty || $0.search.contains(query.lowercased())) } }
    private func score(_ s: Summary) -> Int {
        let site = link.issuer.lowercased(), who = link.account.lowercased()
        return (!site.isEmpty && s.search.contains(site) ? 2 : 0) + (!who.isEmpty && s.search.contains(who) ? 1 : 0)
    }
    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(link.issuer.isEmpty ? (link.account.isEmpty ? "未注明网站" : link.account) : link.issuer).font(.system(size: pt(22), weight: .semibold))
                        if !link.issuer.isEmpty, !link.account.isEmpty { Text(link.account).font(.system(size: pt(15))).foregroundStyle(Ink.sub) }
                    }
                    .padding(.horizontal, 20).padding(.vertical, 8)
                    Button("单独保存") { alone() }.buttonStyle(BigButton(kind: .brass)).disabled(saving).padding(.horizontal, 20).padding(.vertical, 8)
                    if app.visible.contains(where: { Self.hosts.contains($0.kind) }) {
                        SectionTitle("或加到已有的条目").padding(.horizontal, 14)
                        Input(prompt: "搜索", text: $query).padding(.horizontal, 20).padding(.vertical, 8)
                        let hits = logins.filter { score($0) > 0 }.sorted { score($0) > score($1) }
                        ForEach(hits) { row($0) }
                        ForEach(logins.filter { score($0) == 0 }) { row($0) }
                    }
                }
            }
            .background(Ink.bg).foregroundStyle(Ink.text).sheetBar("添加验证码", cancel: { dismiss() })
        }
        .confirmationDialog("替换「\(replacing?.title ?? "")」现有的验证码？", isPresented: Binding(get: { replacing != nil }, set: { if !$0 { replacing = nil } }), titleVisibility: .visible) {
            if let s = replacing { Button("替换", role: .destructive) { add(to: s) } }
        }
    }
    private func row(_ s: Summary) -> some View {
        Button { if s.otp { replacing = s } else { add(to: s) } } label: {
            HStack(spacing: 14) {
                app.tile(s, 42)
                VStack(alignment: .leading, spacing: 2) { Text(s.title).font(.system(size: pt(16), weight: .semibold)); Text(s.subtitle).font(.system(size: pt(14))).foregroundStyle(Ink.sub) }.lineLimit(1)
                Spacer()
                if s.otp { Image(systemName: "timer").foregroundStyle(Ink.sub).accessibilityLabel("已有验证码") }
            }
            .padding(.horizontal, 20).frame(minHeight: ht(62)).contentShape(.rect)
        }
        .buttonStyle(PressStyle()).disabled(saving)
    }
    private func alone() {
        var i = Item()
        i.kind = "otp"; i.title = link.issuer
        i.fields = [.init(id: "otp", label: "验证码", kind: "otp", value: link.url), .init(id: "username", label: "账户", value: link.account)]
        store(i, "已保存验证码")
    }
    private func add(to s: Summary) {
        saving = true
        Task {
            guard var i = await app.item(s.id)?.item else { saving = false; return }
            if let n = i.fields.firstIndex(where: { $0.kind == "otp" }) { i.fields[n].value = link.url }
            else { i.fields.append(.init(id: "otp", label: "验证码", kind: "otp", value: link.url)) }
            store(i, "已加到「\(s.title)」")
        }
    }
    private func store(_ i: Item, _ done: String) {
        saving = true
        Task {
            defer { saving = false }
            if await app.save(i) != nil { app.show(done); dismiss() }
        }
    }
}
