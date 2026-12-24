import QuickLook
import SwiftUI

struct DetailView: View {
    var id: String
    @EnvironmentObject var app: AppState
    var close: (() -> Void)?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.pushed) private var pushed
    @State private var item: Item?
    @State private var conflict = false
    @State private var editing = false
    @State private var history = false
    @State private var shown: Set<String> = []
    @State private var large: String?
    @State private var mails: [Named] = []
    @State private var preview: URL?
    @State private var purging = false
    @State private var exporting = false
    @State private var combining = false

    var body: some View {
        ScrollView {
            if let item {
                VStack(spacing: 14) {
                    hero(item)
                    if conflict { conflictNote }
                    fields(item)
                    if item.kind == "email" { RegistrationList(mail: item) }
                    passkeys(item)
                    if !item.urls.isEmpty { urls(item) }
                    if !item.notes.isEmpty { notes(item) }
                    attachments(item)
                    if !mails.isEmpty { registeredIn }
                    footer(item)
                }
                .padding(.horizontal, 20).padding(.bottom, 40).frame(maxWidth: 620).frame(maxWidth: .infinity)
            }
        }
        .background(Ink.bg).foregroundStyle(Ink.text).inlineTitle("")
        #if os(macOS)
        .macBar { if let item { actions(item) } }
        #else
        .toolbar { if let item { ToolbarItemGroup(placement: .primaryAction) { actions(item) } } }
        #endif
        // 看着一条时新建另一条，系统会沿用这一页，不能留下上一条的内容
        .onChange(of: id) { item = nil; conflict = false; shown = []; large = nil; mails = [] }
        .task(id: "\(id) \(app.revision)") { await load() }
        .sheet(isPresented: $editing) { if let item { NavigationStack { EditView(item: item, isNew: false) { _ in editing = false } }.macSheet(520, 520, close: false) } }
        .sheet(isPresented: $history) { HistoryView(id: id).macSheet(480, 520, close: false) }
        .sheet(isPresented: $combining) { if let item { CombineSheet(item: item).macSheet(440, 520, close: false) } }
        .sheet(isPresented: $exporting) { ExportSheet(ids: [id]).macSheet(420, 340) }
        .sheet(item: Binding(get: { large.map { Large(text: $0) } }, set: { large = $0?.text })) { LargeType(text: $0.text).macSheet(560, 340) }
        .quickLookPreview($preview)
        .onChange(of: preview) { old, new in if new == nil, let old { try? FileManager.default.removeItem(at: old) } }
        .confirmationDialog("永久删除？", isPresented: $purging, titleVisibility: .visible) {
            Button("永久删除", role: .destructive) { Task { await app.purge([id]); leave() } }
        } message: { Text("会从所有同步的设备上删除，无法恢复。") }
    }
    struct Large: Identifiable { var text: String; var id: String { text } }

    @ViewBuilder private func actions(_ item: Item) -> some View {
        Button { Task { await app.edit(id) { $0.favorite = $0.favorite == true ? nil : true } } } label: { Image(systemName: item.favorite == true ? "star.fill" : "star") }
            .accessibilityLabel(item.favorite == true ? "取消收藏" : "收藏")
        #if os(macOS)
        menu(item).labelStyle(.iconOnly).menuStyle(.button).menuIndicator(.hidden).fixedSize()
        #else
        menu(item)
        #endif
        if item.trashed == nil { Button("编辑") { editing = true }.fontWeight(.semibold) }
    }
    /// 分栏里的详情不是推进来的，dismiss 在 Mac 上会关掉整个窗口
    private func leave() { if let close, !pushed { close() } else { dismiss() } }

    private func load() async {
        let l = await app.item(id)
        if Task.isCancelled { return }
        guard let l else { item = nil; return }
        item = l.item; conflict = l.conflict
        mails = (try? await app.core.call("registered_in", ["id": id])) ?? []
    }

    @ViewBuilder private func menu(_ i: Item) -> some View {
        Menu("更多", systemImage: "ellipsis") {
            if i.trashed != nil {
                Button("恢复", systemImage: "arrow.uturn.backward") { Task { await app.edit(id) { $0.trashed = nil } } }
                Button("永久删除", systemImage: "trash.slash", role: .destructive) { purging = true }
            } else {
                Button("修改历史", systemImage: "clock.arrow.circlepath") { history = true }
                if ["login", "password", "otp"].contains(i.kind), app.visible.contains(where: { $0.combinable && $0.id != id }) { Button("合并其他条目", systemImage: "arrow.triangle.merge") { combining = true } }
                Button("加密导出这一条", systemImage: "square.and.arrow.up") { exporting = true }
                Button("制作副本", systemImage: "plus.square.on.square") { Task { var c = i; c.id = ""; c.title = i.label + " 副本"; c.created = 0; c.passkeys = []; c.attachments = []; await app.save(c); app.show("已制作副本") } }
                Button("移到废纸篓", systemImage: "trash", role: .destructive) { Task { await app.trash(id); leave() } }
            }
        }
    }

    @ViewBuilder private func hero(_ i: Item) -> some View {
        if i.kind == "card" {
            CardFace(title: i.label, number: i.value("number"), holder: i.value("holder"), expires: i.value("expires"), masked: !shown.contains("number"), color: i.color ?? "").padding(.bottom, 6)
        } else {
            VStack(spacing: 12) {
                Tile(title: i.label, kind: i.kind, icon: app.icon(i.kind), size: 76, site: i.urls.first, symbol: i.icon ?? "", tint: i.color ?? "")
                Text(i.label).font(.system(size: pt(26), weight: .semibold)).tracking(-0.4).multilineTextAlignment(.center)
                if !i.tags.isEmpty { HStack(spacing: 6) { ForEach(i.tags, id: \.self) { Text("#" + $0) } }
                .font(.system(size: pt(14), weight: .medium)).foregroundStyle(Ink.sub) }
            }
            .padding(.vertical, 12)
        }
    }
    private var conflictNote: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("两台设备同时改过这一条").font(.system(size: pt(16), weight: .semibold))
            Text("现在显示的是较新的一份，另一份在修改历史里。").font(.subheadline)
            HStack {
                Button("查看历史") { history = true }
                Button("保留这份") { Task { await app.edit(id) { _ in } } }
            }
            .font(.system(size: pt(15), weight: .semibold)).buttonStyle(.bordered).tint(Ink.onBrass)
        }
        .foregroundStyle(Ink.onBrass).padding(18).frame(maxWidth: .infinity, alignment: .leading).background(Ink.brass, in: .rect(cornerRadius: rd(20), style: .continuous))
    }

    @ViewBuilder private func fields(_ i: Item) -> some View {
        let filled = i.fields.filter { !$0.value.isEmpty }
        let sections = filled.map(\.section).reduce(into: [String]()) { if !$0.contains($1) { $0.append($1) } }
        ForEach(sections, id: \.self) { s in
            if !s.isEmpty { SectionTitle(s) }
            VStack(spacing: 0) {
                let list = filled.filter { $0.section == s }
                ForEach(list) { f in
                    FieldRow(field: f, shown: shown.contains(f.id), toggle: { if shown.contains(f.id) { shown.remove(f.id) } else { shown.insert(f.id) } }, large: { large = f.value })
                    if f.id != list.last?.id { Ink.line.frame(height: 1).padding(.leading, 18) }
                }
            }
            .block()
        }
        if i.kind == "wifi", !i.value("ssid").isEmpty { WifiCode(ssid: i.value("ssid"), password: i.value("password")) }
    }
    @ViewBuilder private func passkeys(_ i: Item) -> some View {
        ForEach(i.passkeys) { p in
            HStack(spacing: 14) {
                Image(systemName: "person.badge.key.fill").font(.system(size: pt(19))).foregroundStyle(Ink.onBrass).frame(width: ht(44), height: ht(44)).background(Ink.brass, in: .rect(cornerRadius: rd(14), style: .continuous))
                VStack(alignment: .leading, spacing: 2) {
                    Text("通行密钥").font(.system(size: pt(16), weight: .semibold))
                    Text("\(p.user_name.isEmpty ? p.rp_id : p.user_name) · \(p.rp_id)").font(.system(size: pt(14))).foregroundStyle(Ink.sub).lineLimit(1)
                    Text("\(p.postQuantum ? "后量子 ML-DSA" : "ES256") · \(p.created.date.formatted(date: .abbreviated, time: .omitted))").font(.system(size: pt(13))).foregroundStyle(Ink.sub)
                }
                Spacer()
            }
            .padding(14).block()
        }
    }
    private func urls(_ i: Item) -> some View {
        VStack(spacing: 0) {
            ForEach(i.urls, id: \.self) { u in
                if let url = URL(string: u.contains("://") ? u : "https://\(u)") {
                    Link(destination: url) {
                        HStack { Text(siteHost(u)).lineLimit(1); Spacer(); Image(systemName: "arrow.up.right").foregroundStyle(Ink.sub) }
                            .font(.system(size: pt(17), weight: .medium)).padding(.horizontal, 18).frame(minHeight: ht(54)).contentShape(.rect)
                    }
                    .buttonStyle(PressStyle())
                }
            }
        }
        .block()
    }
    private func notes(_ i: Item) -> some View {
        Text(i.notes).font(.system(size: pt(17))).lineSpacing(4).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding(18).block()
    }
    @ViewBuilder private func attachments(_ i: Item) -> some View {
        ForEach(i.attachments) { a in
            Button { open(a) } label: {
                HStack(spacing: 14) {
                    Image(systemName: "paperclip").font(.system(size: pt(18))).frame(width: 30)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(a.name).font(.system(size: pt(16), weight: .semibold)).lineLimit(1).truncationMode(.middle)
                        Text(Int64(a.size).formatted(.byteCount(style: .file))).font(.system(size: pt(14))).foregroundStyle(Ink.sub)
                    }
                    Spacer()
                }
                .padding(16).block()
            }
            .buttonStyle(PressStyle())
        }
    }
    private func open(_ a: Attachment) {
        Task {
            do {
                let s: String = try await app.core.call("file", ["id": a.id])
                let u = FileManager.default.temporaryDirectory.appending(path: a.name.replacingOccurrences(of: "/", with: "-"))
                #if os(iOS)
                try Data(base64Encoded: s)!.write(to: u, options: [.atomic, .completeFileProtection])
                #else
                try Data(base64Encoded: s)!.write(to: u, options: .atomic)
                #endif
                preview = u // 关闭预览后立即删除
            } catch { app.fail(error) }
        }
    }
    private var registeredIn: some View {
        VStack(spacing: 0) {
            ForEach(mails) { m in
                if let s = app.items.first(where: { $0.id == m.id }) {
                    NavigationLink(value: s) {
                        HStack { Image(systemName: "envelope"); Text("注册邮箱"); Spacer(); Text(m.title).foregroundStyle(Ink.sub).lineLimit(1) }
                            .font(.system(size: pt(16), weight: .medium)).padding(.horizontal, 18).frame(minHeight: ht(54)).contentShape(.rect)
                    }
                    .buttonStyle(PressStyle())
                }
            }
        }
        .block()
    }
    private func footer(_ i: Item) -> some View {
        Text("修改于 \(i.updated.date.formatted(date: .abbreviated, time: .shortened))").font(.footnote).foregroundStyle(Ink.sub).padding(.top, 8)
    }
}

/// 选一条并进来：密码、验证码、通行密钥放到一起
struct CombineSheet: View {
    var item: Item
    @EnvironmentObject var app: AppState
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    /// 同一网站或同名的排在前面
    private var list: [Summary] {
        let words = query.lowercased().split(separator: " ")
        let sites = Set(item.urls.map(siteHost) + item.passkeys.map(\.rp_id) + [item.title]).filter { !$0.isEmpty }.map { $0.lowercased() }
        let all = app.visible.filter { s in s.id != item.id && s.combinable && words.allSatisfy { s.search.contains($0) } }
        let near = all.filter { s in sites.contains { s.search.contains($0) } }
        return near + all.filter { s in !near.contains { $0.id == s.id } }
    }
    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 12) {
                    Note("选中的条目会并入「\(item.label)」，原条目移到废纸篓。")
                    TextField("搜索", text: $query).textFieldStyle(.plain).plainInput().padding(.horizontal, 14).frame(height: ht(44)).block(15)
                    LazyVStack(spacing: 0) {
                        ForEach(list) { s in
                            Button { Task { if await app.act("combine", ["into": item.id, "from": s.id]) { app.show("已合并"); dismiss() } } } label: {
                                HStack(spacing: 14) {
                                    app.tile(s, 40)
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(s.title).font(.system(size: pt(16), weight: .semibold)).lineLimit(1)
                                        Text([s.passkey ? "通行密钥" : nil, s.otp ? "验证码" : nil, s.subtitle.isEmpty ? nil : s.subtitle].compactMap { $0 }.joined(separator: " · ")).font(.system(size: pt(14))).foregroundStyle(Ink.sub).lineLimit(1)
                                    }
                                    Spacer(minLength: 0)
                                }
                                .frame(minHeight: ht(60)).contentShape(.rect)
                            }
                            .buttonStyle(PressStyle()).disabled(app.busy)
                        }
                    }
                }
                .padding(20)
            }
            .background(Ink.bg).foregroundStyle(Ink.text).sheetBar("合并其他条目", cancel: { dismiss() })
        }
    }
}

struct FieldRow: View {
    @EnvironmentObject var app: AppState
    var field: Field, shown: Bool, toggle: () -> Void, large: () -> Void
    @State private var code = ""
    private var hidden: Bool { field.secret || field.kind == "number" }

    var body: some View {
        HStack(spacing: 6) {
            Button { app.copy(field.kind == "otp" ? code : field.value, "已复制\(field.label)") } label: {
                VStack(alignment: .leading, spacing: 5) {
                    Text(field.label).font(.system(size: pt(13), weight: .medium)).foregroundStyle(Ink.sub)
                    value.frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.vertical, isMac ? 8 : 13).contentShape(.rect)
            }
            .buttonStyle(PressStyle()).accessibilityHint("轻点复制")
            if hidden {
                Button(action: toggle) { Image(systemName: shown ? "eye.slash" : "eye").foregroundStyle(Ink.sub).frame(width: 40, height: ht(44)).contentShape(.rect) }.buttonStyle(.plain).accessibilityLabel(shown ? "隐藏\(field.label)" : "显示\(field.label)")
            }
        }
        .padding(.leading, 18).padding(.trailing, hidden ? 8 : 18)
        .contextMenu {
            Button("复制", systemImage: "square.on.square") { app.copy(field.value) }
            if field.kind != "otp" { Button("放大显示", systemImage: "textformat.size.larger", action: large) }
        }
    }
    @ViewBuilder private var value: some View {
        switch field.kind {
        case "otp": OtpView(secret: field.value) { code = $0 }
        case "secret":
            if shown { Text(colored(field.value)).font(.system(size: field.value.count > 80 ? pt(12) : pt(17), design: .monospaced)).multilineTextAlignment(.leading) }
            else { Text("••••••••••").font(.system(size: pt(17))).accessibilityLabel("已隐藏") }
        case "number":
            Text(shown ? grouped(field.value) : "•••• \(field.value.filter { !$0.isWhitespace }.suffix(4))").font(.system(size: pt(17), design: .monospaced))
        case "multiline":
            Text(field.value).font(.system(size: field.id == "public_key" ? pt(13) : pt(17), design: field.id == "public_key" ? .monospaced : .default)).multilineTextAlignment(.leading).lineLimit(field.id == "public_key" ? 3 : nil)
        default: Text(field.value).font(.system(size: pt(17))).multilineTextAlignment(.leading)
        }
    }
}

struct WifiCode: View {
    var ssid: String, password: String
    var body: some View {
        let esc = { (s: String) in s.replacingOccurrences(of: #"([\\;,:"])"#, with: #"\\$1"#, options: .regularExpression) }
        VStack(spacing: 12) {
            QRImage(text: "WIFI:T:WPA;S:\(esc(ssid));P:\(esc(password));;").frame(width: 170, height: 170)
            Text("扫码加入网络").font(.footnote.weight(.medium)).foregroundStyle(Ink.sub)
        }
        .padding(22).frame(maxWidth: .infinity).block()
    }
}

struct LargeType: View {
    var text: String
    var body: some View {
        ScrollView {
            LazyVGrid(columns: [.init(.adaptive(minimum: 54), spacing: 6)], spacing: 6) {
                ForEach(Array(text.enumerated()), id: \.offset) { i, c in
                    VStack(spacing: 4) {
                        Text(colored(String(c))).font(.system(size: pt(34), weight: .medium, design: .monospaced))
                        Text("\(i + 1)").font(.system(size: pt(11))).foregroundStyle(Ink.sub)
                    }
                    .frame(maxWidth: .infinity, minHeight: ht(68)).block(12)
                }
            }
            .padding(20).padding(.top, 16)
        }
        .background(Ink.bg).presentationDetents([.medium, .large])
    }
}

struct HistoryView: View {
    var id: String
    @EnvironmentObject var app: AppState
    @Environment(\.dismiss) private var dismiss
    @State private var list: [Revision] = []
    @State private var shown: String?
    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 10) {
                    ForEach(list) { r in
                        VStack(alignment: .leading, spacing: 10) {
                            HStack {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(r.at.date.formatted(date: .abbreviated, time: .shortened)).font(.system(size: pt(16), weight: .semibold))
                                    Text(r.device).font(.system(size: pt(14))).foregroundStyle(Ink.sub)
                                }
                                Spacer()
                                if r.id == list.first?.id { Text("当前").font(.system(size: pt(14), weight: .semibold)).foregroundStyle(Ink.sub) }
                                else { Button("恢复") { Task { await app.save(r.item); dismiss(); app.show("已恢复到这个版本") } }.font(.system(size: pt(15), weight: .semibold)).buttonStyle(.plain) }
                            }
                            if shown == r.id {
                                ForEach(r.item.fields.filter { !$0.value.isEmpty }) { f in
                                    HStack(alignment: .top) { Text(f.label).foregroundStyle(Ink.sub); Spacer(); Text(f.value).lineLimit(3).font(.system(size: pt(14), design: .monospaced)).multilineTextAlignment(.trailing) }.font(.system(size: pt(14)))
                                }
                            }
                        }
                        .padding(16).block().contentShape(.rect).onTapGesture { withAnimation(.quick) { shown = shown == r.id ? nil : r.id } }
                    }
                }
                .padding(20)
            }
            .background(Ink.bg).foregroundStyle(Ink.text).sheetBar("修改历史", confirm: "完成") { dismiss() }
            .task { list = (try? await app.core.call("history", ["id": id])) ?? [] }
        }
    }
}
