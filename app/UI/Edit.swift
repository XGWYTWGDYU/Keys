import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct EditView: View {
    @State var item: Item
    var isNew: Bool
    var restored: Draft? = nil
    var done: (String) -> Void
    @EnvironmentObject var app: AppState
    @Environment(\.dismiss) private var dismiss
    @State private var generating: Int?
    @State private var tags = ""
    @State private var pickingFile = false
    @State private var importingKey = false
    @State private var styling = false
    /// 只用已保存的网址取图标，正在输入的不联网
    @State private var site: String?
    @State private var files: [(name: String, mime: String, data: Data)] = []
    @State private var otpFor: Int?
    @State private var original: Item?
    @State private var ready = false

    var body: some View {
        ScrollView {
            VStack(spacing: 12) {
                HStack(spacing: 14) {
                    Button { styling = true } label: {
                        Tile(title: item.title.isEmpty ? "?" : item.title, kind: item.kind, icon: app.icon(item.kind), size: 54, site: site, symbol: item.icon ?? "", tint: item.color ?? "")
                            .overlay(alignment: .bottomTrailing) { Image(systemName: "pencil").font(.system(size: 10, weight: .semibold)).foregroundStyle(Ink.text).frame(width: 20, height: 20).background(Ink.raised, in: .circle).overlay { Circle().strokeBorder(Ink.line) }.offset(x: 5, y: 5) }
                    }
                    .buttonStyle(PressStyle()).accessibilityLabel("更改图标")
                    TextField("名称（可选）", text: $item.title).textFieldStyle(.plain).font(.system(size: pt(26), weight: .semibold))
                }
                .padding(.vertical, 8)

                if item.kind == "ssh" { sshTools }
                #if os(iOS)
                if item.kind == "otp", let i = item.fields.firstIndex(where: { $0.kind == "otp" }) { Button { otpFor = i } label: { Label("扫描二维码", systemImage: "qrcode.viewfinder") }.buttonStyle(BigButton(kind: .brass)) }
                #endif
                if !item.fields.isEmpty {
                    VStack(spacing: 0) {
                        ForEach($item.fields) { $f in
                            let i = item.fields.firstIndex { $0.id == f.id } ?? 0
                            fieldEditor($f, i)
                            if f.id != item.fields.last?.id { Ink.line.frame(height: 1).padding(.leading, 18) }
                        }
                    }
                    .block()
                }
                addField
                if ["login", "otp", "software", "membership", "api"].contains(item.kind) { urls }
                ForEach(item.passkeys) { p in
                    HStack {
                        Label("通行密钥 · \(p.rp_id)", systemImage: "person.badge.key.fill").font(.system(size: pt(16), weight: .medium)).lineLimit(1)
                        Spacer()
                        Button { item.passkeys.removeAll { $0.id == p.id } } label: { Image(systemName: "minus.circle.fill").foregroundStyle(Ink.bad) }.buttonStyle(.plain).accessibilityLabel("移除通行密钥")
                    }
                    .padding(18).block()
                }
                SectionTitle("备注")
                TextField("", text: $item.notes, axis: .vertical).textFieldStyle(.plain).lineLimit(item.kind == "note" ? 10... : 3...).font(.system(size: pt(17))).padding(18).block()
                SectionTitle("附件")
                attachments
                SectionTitle("整理")
                VStack(spacing: 0) {
                    HStack { Text("标签").foregroundStyle(Ink.sub); TextField("用空格分隔", text: $tags).textFieldStyle(.plain).multilineTextAlignment(.trailing).plainInput() }
                        .padding(.horizontal, 18).frame(minHeight: ht(54))
                }
                .font(.system(size: pt(16))).block()
            }
            .padding(20).frame(maxWidth: 620).frame(maxWidth: .infinity)
        }
        .scrollDismissesKeyboard(.interactively)
        .background(Ink.bg).foregroundStyle(Ink.text)
        .sheetBar(isNew ? "新建\(app.template(item.kind)?.name ?? "")" : "编辑", cancel: isNew && restored == nil ? nil : { dismiss() }, confirm: "保存", disabled: app.busy, action: save)
        .onAppear {
            app.editing = draft
            guard !ready else { return }
            ready = true
            tags = item.tags.joined(separator: " ")
            if !isNew { site = item.urls.first }
            if let r = restored { files = r.files.map { ($0.name, $0.mime, $0.data) } } else { original = item }
        }
        .onDisappear { app.editing = nil }
        .sheet(isPresented: $styling) { IconPicker(item: $item, site: site, fallback: app.icon(item.kind)).macSheet(460, 560, close: false) }
        .sheet(item: Binding(get: { generating.map { Idx(id: $0) } }, set: { generating = $0?.id })) { i in
            NavigationStack { GeneratorView { item.fields[i.id].value = $0; generating = nil } }.presentationDetents([.large]).macSheet(420, 520)
        }
        #if os(iOS)
        .sheet(item: Binding(get: { otpFor.map { Idx(id: $0) } }, set: { otpFor = $0?.id })) { i in
            ScannerSheet { s in
                guard s.lowercased().hasPrefix("otpauth://totp") else { return false }
                item.fields[i.id].value = s; nameFromOtp(); otpFor = nil; return true
            }
        }
        #endif
        .sheet(isPresented: $importingKey) { SSHImport { apply($0) }.macSheet(480, 420) }
        .fileImporter(isPresented: $pickingFile, allowedContentTypes: [.item], allowsMultipleSelection: true) { r in
            for u in (try? r.get()) ?? [] {
                guard let d = readFile(u) else { continue }
                guard d.count <= 25 << 20 else { app.show("单个附件不能超过 25 MB", bad: true); continue }
                files.append((u.lastPathComponent, UTType(filenameExtension: u.pathExtension)?.preferredMIMEType ?? "", d))
                if item.title.isEmpty { item.title = u.deletingPathExtension().lastPathComponent }
            }
        }
    }
    struct Idx: Identifiable { var id: Int }

    /// 有改动才留草稿
    private func draft() -> Draft? {
        var i = item
        i.tags = tagList
        guard i != original || !files.isEmpty else { return nil }
        return Draft(item: i, isNew: isNew, files: files.map { .init(name: $0.name, mime: $0.mime, data: $0.data) })
    }
    private var tagList: [String] { tags.split(whereSeparator: { " ,，、".contains($0) }).map { $0.replacingOccurrences(of: "#", with: "") } }

    /// otpauth:// 链接里带着网站和账户
    private func nameFromOtp() {
        guard item.kind == "otp", let o = item.fields.first(where: { $0.kind == "otp" })?.value, let c = URLComponents(string: o.trimmingCharacters(in: .whitespacesAndNewlines)), c.scheme?.lowercased() == "otpauth" else { return }
        let label = c.path.drop { $0 == "/" }.split(separator: ":", maxSplits: 1).map { $0.trimmingCharacters(in: .whitespaces) }
        let issuer = c.queryItems?.first { $0.name.lowercased() == "issuer" }?.value ?? (label.count > 1 ? label[0] : "")
        if item.title.isEmpty { item.title = issuer }
        if item.value("username").isEmpty, let a = label.last, a != issuer, let i = item.fields.firstIndex(where: { $0.id == "username" }) { item.fields[i].value = a }
    }
    private func save() {
        nameFromOtp()
        // 类别跟着内容走：验证码加了密码就是登录，登录里只剩验证码就是验证码
        if item.kind == "otp", !item.value("password").isEmpty || !item.passkeys.isEmpty { item.kind = "login" }
        else if item.kind == "login", item.passkeys.isEmpty, item.value("password").isEmpty, item.fields.contains(where: { $0.kind == "otp" && !$0.value.isEmpty }) { item.kind = "otp" }
        // 名称可以不填：核心会从内容里取一个来显示
        item.tags = tagList
        item.fields.removeAll { !isStandard($0) && $0.value.isEmpty }
        Task {
            if item.kind == "otp" {
                guard let o = item.fields.first(where: { $0.kind == "otp" && !$0.value.isEmpty }) else { return app.show("请填入验证码密钥，或扫描二维码", bad: true) }
                do { let _: Totp = try await app.core.call("totp", ["secret": o.value]) } catch { return app.fail(error) }
            }
            guard let id = await app.save(item) else { return }
            for f in files { _ = await app.act("attach", ["id": id, "name": f.name, "mime": f.mime, "data": f.data.base64EncodedString()]) }
            done(id)
        }
    }
    private func isStandard(_ f: Field) -> Bool { app.template(item.kind)?.fields.contains { $0.id == f.id } ?? false }

    @ViewBuilder private func fieldEditor(_ f: Binding<Field>, _ i: Int) -> some View {
        let v = f.wrappedValue
        HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 4) {
                if isStandard(v) { Text(v.label).font(.system(size: pt(13), weight: .medium)).foregroundStyle(Ink.sub) }
                else { TextField("名称", text: f.label).textFieldStyle(.plain).font(.system(size: pt(13), weight: .medium)).foregroundStyle(Ink.sub) }
                TextField(hint(v), text: f.value, axis: ["multiline", "secret"].contains(v.kind) ? .vertical : .horizontal)
                    .textFieldStyle(.plain).plainInput().keyboard(for: v.kind).lineLimit(1...5)
                    .font(.system(size: pt(17), design: ["secret", "number", "otp"].contains(v.kind) ? .monospaced : .default))
                    .accessibilityLabel(v.label)
                if v.id == "password", !v.value.isEmpty { LiveStrength(password: v.value) }
            }
            if v.kind == "secret", v.id == "password" {
                Button { generating = i } label: { Image(systemName: "dice").frame(width: 40, height: ht(44)).contentShape(.rect) }.buttonStyle(.plain).accessibilityLabel("生成密码")
            }
            #if os(iOS)
            if v.kind == "otp", item.kind != "otp" { Button { otpFor = i } label: { Image(systemName: "qrcode.viewfinder").frame(width: 40, height: ht(44)).contentShape(.rect) }.buttonStyle(.plain).accessibilityLabel("扫描二维码") }
            #endif
            if !isStandard(v) {
                Button { item.fields.removeAll { $0.id == v.id } } label: { Image(systemName: "minus.circle.fill").foregroundStyle(Ink.bad).frame(width: 40, height: ht(44)).contentShape(.rect) }.buttonStyle(.plain).accessibilityLabel("移除\(v.label)")
            }
        }
        .padding(.leading, 18).padding(.trailing, 10).padding(.vertical, isMac ? 8 : 12)
    }
    private func hint(_ f: Field) -> String {
        if f.id == "username" && item.kind != "email" { return "可选" }
        return switch f.kind { case "month": "2028-06"; case "date": "2028-06-30"; case "otp": "密钥或 otpauth:// 链接"; case "phone": "+86"; default: "" }
    }
    private var addField: some View {
        Menu {
            Button("文本") { add("新字段", "text") }
            Button("隐藏内容") { add("新字段", "secret") }
            if item.kind == "otp" { Button("密码") { item.fields.append(.init(id: "password", label: "密码", kind: "secret")) }.disabled(item.fields.contains { $0.id == "password" }) }
            if !item.fields.contains(where: { $0.kind == "otp" }) { Button("验证码") { add("验证码", "otp") } }
            Button("邮箱") { add("邮箱", "email") }
            Button("电话") { add("电话", "phone") }
            Button("日期") { add("日期", "date") }
            Button("多行文本") { add("新字段", "multiline") }
        } label: { Label("添加字段", systemImage: "plus").font(.system(size: pt(16), weight: .semibold)).foregroundStyle(Ink.text).frame(maxWidth: .infinity, minHeight: ht(50)).block() }
            .buttonStyle(.plain)
    }
    private func add(_ label: String, _ kind: String) { item.fields.append(.init(id: UUID().uuidString, label: label, kind: kind)) }

    private var urls: some View {
        VStack(spacing: 0) {
            ForEach(item.urls.indices, id: \.self) { i in
                HStack {
                    TextField("网址（可选）", text: Binding(get: { item.urls.indices.contains(i) ? item.urls[i] : "" }, set: { if item.urls.indices.contains(i) { item.urls[i] = $0 } }))
                        .textFieldStyle(.plain).plainInput().keyboard(for: "url").font(.system(size: pt(17)))
                    if item.urls.count > 1 { Button { item.urls.remove(at: i) } label: { Image(systemName: "minus.circle.fill").foregroundStyle(Ink.bad) }.buttonStyle(.plain).accessibilityLabel("移除网址") }
                }
                .padding(.horizontal, 18).frame(minHeight: ht(54))
                Ink.line.frame(height: 1).padding(.leading, 18)
            }
            Button { item.urls.append("") } label: { Label("添加网址", systemImage: "plus").font(.system(size: pt(16), weight: .semibold)).frame(maxWidth: .infinity, minHeight: ht(50)).contentShape(.rect) }.buttonStyle(.plain)
        }
        .block()
    }
    private var attachments: some View {
        VStack(spacing: 0) {
            ForEach(item.attachments) { a in fileRow(a.name) { item.attachments.removeAll { $0.id == a.id } } }
            ForEach(files.indices, id: \.self) { i in fileRow(files[i].name) { files.remove(at: i) } }
            Button { pickingFile = true } label: { Label("添加文件", systemImage: "paperclip").font(.system(size: pt(16), weight: .semibold)).frame(maxWidth: .infinity, minHeight: ht(50)).contentShape(.rect) }.buttonStyle(.plain)
        }
        .block()
    }
    private func fileRow(_ name: String, _ remove: @escaping () -> Void) -> some View {
        HStack { Text(name).lineLimit(1).truncationMode(.middle); Spacer(); Button(action: remove) { Image(systemName: "minus.circle.fill").foregroundStyle(Ink.bad) }.buttonStyle(.plain).accessibilityLabel("移除 \(name)") }
            .padding(.horizontal, 18).frame(minHeight: ht(50))
    }
    private var sshTools: some View {
        HStack(spacing: 10) {
            Menu { Button("Ed25519（推荐）") { generate("ed25519") }; Button("RSA 4096") { generate("rsa") } } label: {
                Text(app.busy ? "正在生成…" : "生成新密钥").font(.system(size: pt(16), weight: .semibold)).foregroundStyle(Ink.onBrass).frame(maxWidth: .infinity, minHeight: ht(50)).background(Ink.brass, in: .rect(cornerRadius: rd(18), style: .continuous))
            }
            .buttonStyle(.plain)
            Button { importingKey = true } label: { Text("导入私钥").font(.system(size: pt(16), weight: .semibold)).frame(maxWidth: .infinity, minHeight: ht(50)).block(18) }.buttonStyle(PressStyle())
        }
        .disabled(app.busy)
    }
    private func generate(_ alg: String) {
        Task { _ = await app.perform { apply(try await app.core.call("ssh_generate", ["alg": alg, "comment": item.title])) } }
    }
    private func apply(_ k: Item) {
        if item.title.isEmpty { item.title = k.title }
        for f in k.fields {
            if let i = item.fields.firstIndex(where: { $0.id == f.id }) { item.fields[i].value = f.value } else { item.fields.append(f) }
        }
    }
}

struct LiveStrength: View {
    var password: String
    @State private var s: Strength?
    var body: some View { StrengthBar(score: s?.score ?? 0).padding(.top, 4).task(id: password) { s = try? await KeysCore.shared.call("strength", ["password": password]) } }
}

struct SSHImport: View {
    var done: (Item) -> Void
    @EnvironmentObject var app: AppState
    @Environment(\.dismiss) private var dismiss
    @State private var pem = ""
    @State private var pass = ""
    @State private var needsPass = false
    @State private var name = ""
    @State private var picking = false
    var body: some View {
        FormPage(title: "导入私钥", text: "OpenSSH 或 RSA PEM 格式。") {
            Button { picking = true } label: { Label("选择文件", systemImage: "doc") }.buttonStyle(BigButton(kind: .quiet))
            TextField("-----BEGIN OPENSSH PRIVATE KEY-----", text: $pem, axis: .vertical).textFieldStyle(.plain).plainInput().lineLimit(6...10).font(.system(size: pt(13), design: .monospaced)).padding(18).block()
            if needsPass { SecretInput(prompt: "密钥口令", text: $pass, auto: true) }
            Button("导入", action: go).buttonStyle(BigButton()).disabled(pem.isEmpty)
        }
        .fileImporter(isPresented: $picking, allowedContentTypes: [.item]) { r in
            if case .success(let u) = r, let d = readFile(u), let s = String(data: d, encoding: .utf8) { pem = s; name = u.lastPathComponent; go() } else { app.show("无法读取这个文件", bad: true) }
        }
    }
    private func go() {
        Task {
            do { done(try await app.core.call("ssh_import", ["pem": pem, "passphrase": pass, "title": name])); dismiss() } catch let e as KeysError where e.code == "ssh_passphrase" {
                if needsPass { app.fail(e) }
                needsPass = true
            } catch { app.fail(error) }
        }
    }
}
