import SwiftUI

/// 「这个邮箱注册过哪些网站」。每条可以绑定库里的登录或通行密钥，也可以只是一行记录。
struct RegistrationList: View {
    var mail: Item
    @EnvironmentObject var app: AppState
    @State private var suggestions: [Suggestion] = []
    @State private var editing: Registration?
    @State private var query = ""

    private var list: [Registration] {
        mail.regs.filter { query.isEmpty || ($0.site + $0.note).localizedCaseInsensitiveContains(query) }
            .sorted { $0.site.localizedStandardCompare($1.site) == .orderedAscending }
    }
    var body: some View {
        VStack(spacing: 12) {
            HStack(alignment: .firstTextBaseline) {
                Text("注册过的网站").font(.system(size: pt(20), weight: .semibold))
                Text("\(mail.regs.count)").font(.system(size: pt(17), weight: .semibold)).foregroundStyle(Ink.sub)
                Spacer()
                Button { editing = Registration() } label: { Label("添加", systemImage: "plus").font(.system(size: pt(15), weight: .semibold)).padding(.horizontal, 14).frame(height: ht(36)).foregroundStyle(Ink.bg).background(Ink.text, in: .capsule) }
                    .buttonStyle(PressStyle())
            }
            .padding(.top, 10)
            if !suggestions.isEmpty {
                HStack(spacing: 12) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("库里还有 \(suggestions.count) 个账号用了它").font(.system(size: pt(16), weight: .semibold))
                        Text(suggestions.prefix(3).map(\.site).joined(separator: "、") + (suggestions.count > 3 ? " 等" : "")).font(.system(size: pt(14))).lineLimit(1)
                    }
                    Spacer()
                    Button("全部加入") { let add = suggestions.map(\.registration); Task { await app.edit(mail.id) { $0.regs += add } } }
                        .font(.system(size: pt(15), weight: .semibold)).buttonStyle(PressStyle())
                }
                .foregroundStyle(Ink.onBrass).padding(16).background(Ink.brass, in: .rect(cornerRadius: rd(20), style: .continuous))
            }
            if mail.regs.count > 8 { Input(prompt: "在 \(mail.regs.count) 条里搜索", text: $query) }
            if list.isEmpty {
                Text(mail.regs.isEmpty ? "还没有记录。" : "没有匹配的记录。").foregroundStyle(Ink.sub).frame(maxWidth: .infinity, minHeight: ht(80)).block()
            } else {
                VStack(spacing: 0) {
                    ForEach(list) { r in
                        row(r)
                        if r.id != list.last?.id { Ink.line.frame(height: 1).padding(.leading, 70) }
                    }
                }
                .block()
            }
        }
        .task(id: app.revision) { suggestions = (try? await app.core.call("email_suggestions", ["id": mail.id])) ?? [] }
        .sheet(item: $editing) { r in
            RegistrationEditor(reg: r) { new in Task { await app.edit(mail.id) { m in
                if let i = m.regs.firstIndex(where: { $0.id == new.id && !new.id.isEmpty }) { m.regs[i] = new } else { m.regs.append(new) }
            } } } delete: { Task { await app.edit(mail.id) { $0.regs.removeAll { $0.id == r.id } } } }
            .macSheet(460, 480, close: false)
        }
    }
    private func linked(_ r: Registration) -> Summary? { r.item.flatMap { id in app.items.first { $0.id == id } } }

    private func row(_ r: Registration) -> some View {
        let l = linked(r)
        return HStack(spacing: 12) {
            Button { editing = r } label: {
                HStack(spacing: 12) {
                    Tile(title: r.site, size: 40, site: r.url)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(r.site).font(.system(size: pt(16), weight: .semibold)).lineLimit(1)
                        let sub = r.note.isEmpty ? (r.url.isEmpty ? "" : siteHost(r.url)) : r.note
                        if !sub.isEmpty { Text(sub).font(.system(size: pt(14))).foregroundStyle(Ink.sub).lineLimit(1) }
                    }
                    Spacer(minLength: 4)
                }
                .contentShape(.rect)
            }
            .buttonStyle(PressStyle()).accessibilityHint("编辑记录")
            if let l {
                NavigationLink(value: l) {
                    Image(systemName: r.passkey != nil ? "person.badge.key.fill" : "key.horizontal.fill").font(.system(size: pt(15))).frame(width: ht(40), height: ht(40)).background(Ink.raised, in: .rect(cornerRadius: rd(13), style: .continuous))
                }
                .buttonStyle(PressStyle()).accessibilityLabel("打开绑定的\(r.passkey != nil ? "通行密钥" : "登录")：\(l.title)")
            }
        }
        .padding(.horizontal, 14).frame(minHeight: ht(64))
    }
}

struct RegistrationEditor: View {
    @State var reg: Registration
    var save: (Registration) -> Void
    var delete: () -> Void
    @EnvironmentObject var app: AppState
    @Environment(\.dismiss) private var dismiss
    @State private var picking = false
    @State private var linkedItem: Item?

    private var linked: Summary? { reg.item.flatMap { id in app.items.first { $0.id == id } } }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 12) {
                    Input(prompt: "网站或服务名称", text: $reg.site)
                    Input(prompt: "网址（可选）", text: $reg.url, kind: "url")
                    Input(prompt: "备注（可选）", text: $reg.note)
                    SectionTitle("绑定")
                    if let l = linked {
                        VStack(spacing: 0) {
                            HStack(spacing: 12) {
                                app.tile(l, 40)
                                VStack(alignment: .leading) { Text(l.title).font(.system(size: pt(16), weight: .semibold)); Text(l.subtitle).font(.system(size: pt(14))).foregroundStyle(Ink.sub) }
                                Spacer()
                                Button("解除") { reg.item = nil; reg.passkey = nil }.font(.system(size: pt(15), weight: .semibold)).foregroundStyle(Ink.bad).buttonStyle(.plain)
                            }
                            .padding(14)
                            ForEach(linkedItem?.passkeys ?? []) { p in
                                Ink.line.frame(height: 1).padding(.leading, 66)
                                Button { reg.passkey = reg.passkey == p.id ? nil : p.id } label: {
                                    HStack(spacing: 12) {
                                        Image(systemName: "person.badge.key.fill").frame(width: 40)
                                        Text("通行密钥 \(p.user_name)").font(.system(size: pt(15), weight: .medium)).lineLimit(1)
                                        Spacer()
                                        Image(systemName: reg.passkey == p.id ? "checkmark.circle.fill" : "circle").foregroundStyle(reg.passkey == p.id ? Ink.text : Ink.sub)
                                    }
                                    .padding(.horizontal, 14).frame(minHeight: ht(50)).contentShape(.rect)
                                }
                                .buttonStyle(PressStyle()).accessibilityAddTraits(reg.passkey == p.id ? .isSelected : [])
                            }
                        }
                        .block()
                    } else {
                        Button { picking = true } label: { Label("从库里选择", systemImage: "link") }.buttonStyle(BigButton(kind: .quiet))
                    }
                    if !reg.id.isEmpty { Button("删除这条记录") { delete(); dismiss() }.buttonStyle(BigButton(kind: .danger)).padding(.top, 20) }
                }
                .padding(20)
            }
            .background(Ink.bg).foregroundStyle(Ink.text).sheetBar(reg.id.isEmpty ? "添加记录" : "编辑记录", cancel: { dismiss() }, confirm: "保存", disabled: reg.site.trimmingCharacters(in: .whitespaces).isEmpty) { save(reg); dismiss() }
            .task(id: reg.item) { linkedItem = reg.item == nil ? nil : await app.item(reg.item!)?.item }
            .sheet(isPresented: $picking) {
                ItemPicker { s in
                    reg.item = s.id
                    if reg.site.isEmpty { reg.site = s.title }
                    if reg.url.isEmpty { reg.url = s.url ?? "" }
                    Task { if let i = await app.item(s.id)?.item, i.value("password").isEmpty { reg.passkey = i.passkeys.first?.id } }
                }
                .macSheet(420, 480, close: false)
            }
        }
    }
}

struct ItemPicker: View {
    var pick: (Summary) -> Void
    @EnvironmentObject var app: AppState
    @Environment(\.dismiss) private var dismiss
    @State private var query = ""
    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVStack(spacing: 0) {
                    Input(prompt: "搜索", text: $query).padding(.horizontal, 20).padding(.bottom, 8)
                    ForEach(app.items.filter { $0.trashed == nil && !["email", "note"].contains($0.kind) && (query.isEmpty || $0.search.contains(query.lowercased())) }.sorted { $0.title < $1.title }) { s in
                        Button { pick(s); dismiss() } label: {
                            HStack(spacing: 14) {
                                app.tile(s, 42)
                                VStack(alignment: .leading, spacing: 2) { Text(s.title).font(.system(size: pt(16), weight: .semibold)); Text(s.subtitle).font(.system(size: pt(14))).foregroundStyle(Ink.sub) }.lineLimit(1)
                                Spacer()
                                if s.passkey { Image(systemName: "person.badge.key.fill").foregroundStyle(Ink.sub) }
                            }
                            .padding(.horizontal, 20).frame(minHeight: ht(62)).contentShape(.rect)
                        }
                        .buttonStyle(PressStyle())
                    }
                }
            }
            .background(Ink.bg).foregroundStyle(Ink.text).sheetBar("选择条目", cancel: { dismiss() })
        }
    }
}
