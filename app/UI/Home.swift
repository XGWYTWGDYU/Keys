import SwiftUI

#if os(iOS)
enum PhoneTab: Hashable { case home, security, generator, me, add }

/// 加号只是按钮：在系统切换标签页之前拦下来，否则底下会闪过一帧空白页
private struct AddTabTap: UIViewRepresentable {
    var tap: () -> Void
    final class Guard: NSObject, UITabBarControllerDelegate {
        weak var next: (any UITabBarControllerDelegate)?
        var tap: () -> Void = {}
        func tabBarController(_ c: UITabBarController, shouldSelectTab t: UITab) -> Bool {
            if t === c.tabs.last { tap(); return false }
            return next?.tabBarController?(c, shouldSelectTab: t) ?? true
        }
        // 其余照旧交给 SwiftUI
        override func responds(to s: Selector!) -> Bool { super.responds(to: s) || next?.responds(to: s) == true }
        override func forwardingTarget(for s: Selector!) -> Any? { next }
    }
    final class Probe: UIView {
        let keep = Guard()
        override func didMoveToWindow() { super.didMoveToWindow(); DispatchQueue.main.async { self.attach() } }
        func attach() {
            func find(_ v: UIViewController?) -> UITabBarController? { (v as? UITabBarController) ?? v?.children.lazy.compactMap(find).first }
            guard let c = find(window?.rootViewController), c.delegate !== keep else { return }
            keep.next = c.delegate
            c.delegate = keep
        }
    }
    func makeUIView(context: Context) -> Probe { let p = Probe(); p.isUserInteractionEnabled = false; return p }
    func updateUIView(_ p: Probe, context: Context) { p.keep.tap = tap; DispatchQueue.main.async { p.attach() } }
}

/// 系统标签栏（液态玻璃），➕ 单独一颗；它只弹出新建，不会被选中
struct PhoneRoot: View {
    @EnvironmentObject var app: AppState
    @State private var tab = PhoneTab.home
    @State private var adding = false
    @State private var paths: [PhoneTab: NavigationPath] = [:]

    var body: some View {
        TabView(selection: Binding(get: { tab }, set: { t in
            if t == .add { adding = true } else if t == tab { paths[t] = .init() } else { tab = t }
            Platform.haptic()
        })) {
            Tab("条目", systemImage: "square.stack", value: PhoneTab.home) { stack(.home) { HomeView() } }
            Tab("检查", systemImage: "shield", value: PhoneTab.security) { stack(.security) { SecurityView() } }
            Tab("生成器", systemImage: "dice", value: PhoneTab.generator) { stack(.generator) { GeneratorView() } }
            Tab("我的", systemImage: "person", value: PhoneTab.me) { stack(.me) { MeView() } }
            Tab("新建", systemImage: "plus", value: PhoneTab.add, role: addRole) { Ink.bg.ignoresSafeArea() }
        }
        .tint(Ink.accent)
        .background { AddTabTap { adding = true; Platform.haptic() } }
        .sheet(isPresented: $adding) { NewItemSheet { s in tab = .home; paths[.home] = NavigationPath([s]) } }
    }
    private var addRole: TabRole { if #available(iOS 27, *) { .prominent } else { .search } }
    private func stack(_ t: PhoneTab, @ViewBuilder _ root: () -> some View) -> some View {
        NavigationStack(path: Binding(get: { paths[t] ?? .init() }, set: { paths[t] = $0 })) {
            root().navigationDestination(for: Summary.self) { DetailView(id: $0.id) }
        }
        .tint(Ink.text)
    }
}
#endif

struct HomeView: View {
    @EnvironmentObject var app: AppState
    @EnvironmentObject var sync: SyncEngine
    @State private var query = ""
    @State private var kind: String?
    @State private var tag: String?

    private var list: [Summary] {
        let words = query.lowercased().split(separator: " ")
        return app.visible.filter { s in
            (kind == nil || s.isIn(kind!)) && (tag == nil || s.tags.contains(tag!)) && words.allSatisfy { s.search.contains($0) }
        }
    }
    var body: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                if app.items.isEmpty {
                    Empty(icon: "key", title: "还没有条目", text: "点加号新建，或在「我的」里导入。").padding(.top, 60)
                } else {
                    if query.isEmpty && kind == nil && tag == nil { favorites }
                    chips
                    if kind == "card" && query.isEmpty { CardStack(cards: list).padding(20) } else {
                        ForEach(list) { ItemRow(item: $0) }
                    }
                    if list.isEmpty { Empty(icon: "magnifyingglass", title: "没有找到") }
                }
            }
            .padding(.bottom, 24).frame(maxWidth: 700).frame(maxWidth: .infinity)
        }
        .scrollDismissesKeyboard(.immediately)
        .background(Ink.bg)
        .safeAreaInset(edge: .top, spacing: 0) { header }
        #if os(iOS)
        .toolbarVisibility(.hidden, for: .navigationBar)
        #endif
    }

    private var header: some View {
        VStack(spacing: 12) {
            HStack {
                Text("Keys").font(.system(size: pt(28), weight: .semibold)).tracking(-0.5).accessibilityAddTraits(.isHeader)
                Spacer()
                if sync.nearby > 0 {
                    Image(systemName: "arrow.triangle.2.circlepath").font(.system(size: pt(16), weight: .semibold)).foregroundStyle(Ink.good)
                        .symbolEffect(.rotate, isActive: sync.phase == .syncing).accessibilityLabel("附近有 \(sync.nearby) 台设备")
                }
                Button { app.lock(byHand: true) } label: { Image(systemName: "lock").font(.system(size: pt(18), weight: .semibold)).frame(width: ht(44), height: ht(44)).contentShape(.rect) }
                    .buttonStyle(PressStyle()).accessibilityLabel("锁定")
            }
            HStack(spacing: 10) {
                Image(systemName: "magnifyingglass").foregroundStyle(Ink.sub)
                TextField("搜索", text: $query).textFieldStyle(.plain).plainInput()
                if !query.isEmpty { Button { query = "" } label: { Image(systemName: "xmark.circle.fill").foregroundStyle(Ink.sub) }.buttonStyle(.plain).accessibilityLabel("清除") }
            }
            .font(.system(size: pt(17))).padding(.horizontal, 14).frame(height: ht(44)).block(15)
        }
        .padding(.horizontal, 20).padding(.top, 4).padding(.bottom, 10).background(Ink.bg)
    }

    @ViewBuilder private var favorites: some View {
        let fav = app.visible.filter(\.favorite)
        if !fav.isEmpty {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(alignment: .top, spacing: 16) {
                    ForEach(fav) { s in
                        NavigationLink(value: s) {
                            VStack(spacing: 7) {
                                app.tile(s, 56)
                                Text(s.title).font(.system(size: pt(12), weight: .medium)).lineLimit(1)
                            }
                            .frame(width: 66)
                        }
                        .buttonStyle(PressStyle()).contextMenu { RowMenu(item: s) }
                    }
                }
                .padding(.horizontal, 20).padding(.vertical, 10)
            }
        }
    }
    @ViewBuilder private var chips: some View {
        let tags = Array(Set(app.visible.flatMap(\.tags))).sorted()
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                chip("全部", kind == nil && tag == nil) { kind = nil; tag = nil }
                ForEach(app.categories) { t in chip(t.name, kind == t.id) { kind = kind == t.id ? nil : t.id; tag = nil } }
                ForEach(tags, id: \.self) { t in chip("#" + t, tag == t) { tag = tag == t ? nil : t; kind = nil } }
            }
            .padding(.horizontal, 20).padding(.vertical, 8)
        }
    }
    private func chip(_ t: String, _ on: Bool, _ act: @escaping () -> Void) -> some View {
        Button { withAnimation(.quick, act) } label: {
            Text(t).font(.system(size: pt(15), weight: .semibold)).padding(.horizontal, 15).frame(height: ht(36))
                .foregroundStyle(on ? Ink.bg : Ink.text).background(on ? Ink.text : Ink.card, in: .capsule)
        }
        .buttonStyle(PressStyle()).accessibilityAddTraits(on ? .isSelected : [])
    }
}

struct ItemRow: View {
    @EnvironmentObject var app: AppState
    var item: Summary
    var body: some View {
        NavigationLink(value: item) {
            HStack(spacing: 14) {
                app.tile(item)
                VStack(alignment: .leading, spacing: 3) {
                    HStack(spacing: 6) {
                        Text(item.title).font(.system(size: pt(17), weight: .semibold)).lineLimit(1)
                        if item.otp, item.kind != "otp" { Image(systemName: "timer").font(.system(size: pt(11))).foregroundStyle(Ink.sub).accessibilityLabel("有验证码") }
                        if item.passkey { Image(systemName: "person.badge.key.fill").font(.system(size: pt(11))).foregroundStyle(Ink.sub).accessibilityLabel("有通行密钥") }
                        if item.conflict { Circle().fill(Ink.bad).frame(width: 7, height: 7).accessibilityLabel("有冲突") }
                    }
                    if !item.subtitle.isEmpty { Text(item.subtitle).font(.system(size: pt(15))).foregroundStyle(Ink.sub).lineLimit(1).truncationMode(.middle) }
                }
                Spacer(minLength: 8)
                if !["note", "document"].contains(item.kind) {
                    Button { Task { await app.copyMain(item) } } label: { Image(systemName: "square.on.square").font(.system(size: pt(16), weight: .medium)).foregroundStyle(Ink.sub).frame(width: ht(44), height: ht(44)).contentShape(.rect) }
                        .buttonStyle(PressStyle()).accessibilityLabel("复制 \(item.title)")
                }
            }
            .padding(.leading, 20).padding(.trailing, 10).frame(minHeight: ht(68)).contentShape(.rect)
        }
        .buttonStyle(PressStyle()).contextMenu { RowMenu(item: item) }
    }
}
struct RowMenu: View {
    @EnvironmentObject var app: AppState
    var item: Summary
    var body: some View {
        Button("复制", systemImage: "square.on.square") { Task { await app.copyMain(item) } }
        Button(item.favorite ? "取消收藏" : "收藏", systemImage: item.favorite ? "star.slash" : "star") { Task { await app.edit(item.id) { $0.favorite = item.favorite ? nil : true } } }
        Button("移到废纸篓", systemImage: "trash", role: .destructive) { Task { await app.trash(item.id) } }
    }
}

struct CardStack: View {
    @EnvironmentObject var app: AppState
    var cards: [Summary]
    @State private var full: [String: Item] = [:]
    var body: some View {
        VStack(spacing: -130) {
            ForEach(cards) { c in
                NavigationLink(value: c) {
                    let i = full[c.id]
                    CardFace(title: c.title, number: i?.value("number") ?? "", holder: i?.value("holder") ?? "", expires: i?.value("expires") ?? "")
                        .shadow(color: .black.opacity(0.18), radius: 10, y: -2)
                }
                .buttonStyle(PressStyle())
            }
        }
        .frame(maxWidth: .infinity)
        .task(id: app.revision) { for c in cards { full[c.id] = await app.item(c.id)?.item } }
    }
}

struct NewItemSheet: View {
    @EnvironmentObject var app: AppState
    @Environment(\.dismiss) private var dismiss
    var created: (Summary) -> Void
    var body: some View {
        NavigationStack {
            ScrollView {
                LazyVGrid(columns: [.init(.adaptive(minimum: 100), spacing: 10)], spacing: 10) {
                    ForEach(app.templates) { t in
                        NavigationLink {
                            EditView(item: blank(t), isNew: true) { id in
                                dismiss()
                                if let s = app.items.first(where: { $0.id == id }) { created(s) }
                            }
                            .environment(\.pushed, true)
                        } label: {
                            VStack(spacing: 10) {
                                Image(systemName: t.icon).font(.system(size: pt(22), weight: .medium)).frame(height: 28)
                                Text(t.name).font(.system(size: pt(14), weight: .semibold))
                            }
                            .frame(maxWidth: .infinity, minHeight: ht(96)).block()
                        }
                        .buttonStyle(PressStyle())
                    }
                }
                .padding(20).padding(.top, isMac ? -12 : 0)
            }
            .background(Ink.bg).foregroundStyle(Ink.text).sheetBar("新建", cancel: { dismiss() })
        }
        .macSheet(520, 500, close: false)
    }
    private func blank(_ t: Template) -> Item {
        var i = Item()
        i.kind = t.id
        i.fields = t.fields.map { .init(id: $0.id, label: $0.label, kind: $0.kind) }
        if t.id == "login" { i.urls = [""] }
        return i
    }
}

/// iPad 与 Mac：三栏
struct SplitRoot: View {
    @EnvironmentObject var app: AppState
    @EnvironmentObject var sync: SyncEngine
    enum Place: Hashable { case all, favorites, kind(String), tag(String), security, generator, me }
    @State private var place: Place? = .all
    @State private var selected: Summary?
    @State private var query = ""
    @State private var adding = false

    private var list: [Summary] {
        app.visible.filter { s in
            switch place {
            case .favorites: guard s.favorite else { return false }
            case .kind(let k): guard s.isIn(k) else { return false }
            case .tag(let t): guard s.tags.contains(t) else { return false }
            default: break
            }
            return query.lowercased().split(separator: " ").allSatisfy { s.search.contains($0) }
        }
    }
    private var tool: Bool { [.security, .generator, .me].contains(place) }

    var body: some View {
        HStack(spacing: 0) {
            sidebar.frame(width: isMac ? 200 : 216).background(Ink.card)
            if tool {
                NavigationStack {
                    Group {
                        switch place { case .security: SecurityView(); case .generator: GeneratorView(); default: SettingsSplit() }
                    }
                    .navigationDestination(for: Summary.self) { DetailView(id: $0.id).environment(\.pushed, true) }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity).id(place)
            } else {
                column.frame(width: isMac ? 290 : 320)
                Ink.line.frame(width: 1).ignoresSafeArea()
                if let s = selected {
                    NavigationStack { DetailView(id: s.id, close: { selected = nil }).navigationDestination(for: Summary.self) { DetailView(id: $0.id).environment(\.pushed, true) } }.frame(maxWidth: .infinity, maxHeight: .infinity).id(s.id)
                } else {
                    KeyLogo().foregroundStyle(Ink.line).frame(width: 50, height: 100).frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        .underTitleBar()
        .sheet(isPresented: $adding) { NewItemSheet { s in
            // 留在当前分类；新条目不属于这里时才换到它自己的分类
            query = ""
            if !list.contains(where: { $0.id == s.id }) { place = .kind(s.kind) }
            selected = s
        } }
    }
    private var sidebar: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text("Keys").font(.system(size: pt(22), weight: .semibold)).padding(.horizontal, 10).padding(.top, isMac ? 38 : 20).padding(.bottom, 10)
            ScrollView {
                VStack(spacing: 2) {
                    row(.all, "全部", "square.stack"); row(.favorites, "收藏", "star")
                    ForEach(app.categories) { t in row(.kind(t.id), t.name, t.icon) }
                    ForEach(Array(Set(app.visible.flatMap(\.tags))).sorted(), id: \.self) { row(.tag($0), $0, "number") }
                }
            }
            row(.security, "安全检查", "shield"); row(.generator, "生成器", "dice"); row(.me, "我的", "person")
        }
        .padding(10)
    }
    private func row(_ p: Place, _ t: String, _ icon: String) -> some View {
        Button { place = p; if let s = selected, !list.contains(where: { $0.id == s.id }) { selected = nil } } label: {
            HStack(spacing: 10) { Image(systemName: icon).frame(width: 22); Text(t).lineLimit(1); Spacer() }
                .font(.system(size: pt(15), weight: place == p ? .semibold : .medium)).padding(.horizontal, 10).frame(height: ht(38))
                .background(place == p ? Ink.raised : .clear, in: .rect(cornerRadius: rd(11), style: .continuous)).contentShape(.rect)
        }
        .buttonStyle(.plain).accessibilityAddTraits(place == p ? .isSelected : [])
    }
    private var column: some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                TextField("搜索", text: $query).textFieldStyle(.plain).plainInput().padding(.horizontal, 14).frame(height: ht(40)).block(13)
                Button { adding = true } label: { Image(systemName: "plus").font(.system(size: pt(16), weight: .semibold)).foregroundStyle(Ink.onBrass).frame(width: ht(40), height: ht(40)).background(Ink.brass, in: .rect(cornerRadius: rd(13), style: .continuous)) }
                    .buttonStyle(PressStyle()).accessibilityLabel("新建").keyboardShortcut("n")
            }
            .padding(14).padding(.top, isMac ? -6 : 0) // Mac：与窗口按钮、详情操作在同一行
            ScrollView {
                LazyVStack(spacing: 2) {
                    ForEach(list) { s in
                        Button { selected = s } label: {
                            HStack(spacing: 12) {
                                app.tile(s, 38)
                                VStack(alignment: .leading, spacing: 2) {
                                    HStack(spacing: 6) {
                                        Text(s.title).font(.system(size: pt(15), weight: .semibold)).lineLimit(1)
                                        if s.otp, s.kind != "otp" { Image(systemName: "timer").font(.system(size: pt(10))).foregroundStyle(Ink.sub).accessibilityLabel("有验证码") }
                                        if s.passkey { Image(systemName: "person.badge.key.fill").font(.system(size: pt(10))).foregroundStyle(Ink.sub).accessibilityLabel("有通行密钥") }
                                        if s.conflict { Circle().fill(Ink.bad).frame(width: 7, height: 7).accessibilityLabel("有冲突") }
                                    }
                                    if !s.subtitle.isEmpty { Text(s.subtitle).font(.system(size: pt(13))).foregroundStyle(Ink.sub).lineLimit(1) }
                                }
                                Spacer(minLength: 0)
                            }
                            .padding(.horizontal, 10).frame(height: isMac ? 46 : 56)
                            .background(selected?.id == s.id ? Ink.card : .clear, in: .rect(cornerRadius: rd(14), style: .continuous)).contentShape(.rect)
                        }
                        .buttonStyle(.plain).contextMenu { RowMenu(item: s) }
                    }
                    if list.isEmpty { Empty(icon: "tray", title: query.isEmpty ? "还没有条目" : "没有找到") }
                }
                .padding(.horizontal, 10)
            }
        }
    }
}
