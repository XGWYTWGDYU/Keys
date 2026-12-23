import AuthenticationServices
import SwiftUI
import UniformTypeIdentifiers

struct MeView: View {
    @EnvironmentObject var app: AppState
    @EnvironmentObject var sync: SyncEngine
    var body: some View {
        ScrollView {
            VStack(spacing: 14) {
                NavigationLink(value: Page.devices) {
                    VStack(alignment: .leading, spacing: 16) {
                        HStack(spacing: -10) {
                            ForEach(app.devices.prefix(5)) { d in
                                Image(systemName: deviceIcon(d.platform)).font(.system(size: pt(19), weight: .medium)).foregroundStyle(Ink.brass).frame(width: ht(48), height: ht(48)).background(Ink.onBrass, in: .circle).overlay { Circle().stroke(Ink.brass, lineWidth: 3) }
                            }
                            Spacer()
                            Image(systemName: "arrow.right").font(.system(size: pt(17), weight: .semibold))
                        }
                        VStack(alignment: .leading, spacing: 3) {
                            Text("\(app.devices.count) 台设备").font(.system(size: pt(24), weight: .semibold))
                            Text(syncText).font(.system(size: pt(15), weight: .medium))
                        }
                    }
                    .foregroundStyle(Ink.onBrass).padding(20).background(Ink.brass, in: .rect(cornerRadius: rd(28), style: .continuous))
                }
                .buttonStyle(PressStyle())
                group {
                    link(.unlock, "解锁与主密码", "lock"); line
                    link(.autofill, "自动填充与通行密钥", "text.cursor"); line
                    #if os(macOS)
                    link(.browser, "浏览器与 SSH", "globe"); line
                    #endif
                    link(.backup, "备份", "externaldrive")
                }
                group {
                    link(.transfer, "导入与导出", "arrow.left.arrow.right"); line
                    link(.trash, "废纸篓", "trash", app.items.filter { $0.trashed != nil }.count)
                }
            }
            .padding(20).frame(maxWidth: 620).frame(maxWidth: .infinity)
        }
        .background(Ink.bg).foregroundStyle(Ink.text).inlineTitle("我的")
        .navigationDestination(for: Page.self) { $0.view }
    }
    typealias Page = SettingsPage

    private var syncText: String { app.status.rejoin == true ? "需要用配对码重新连接" : sync.summary(app.devices.count) }
    private func link(_ p: Page, _ t: String, _ icon: String, _ n: Int = 0) -> some View {
        NavigationLink(value: p) { NavRow(title: t, icon: icon, trailing: n > 0 ? "\(n)" : "") }.buttonStyle(PressStyle())
    }
    private func group<C: View>(@ViewBuilder _ c: () -> C) -> some View { VStack(spacing: 0, content: c).block() }
    private var line: some View { Ink.line.frame(height: 1).padding(.leading, 56) }
}
enum SettingsPage: Hashable, CaseIterable {
    case devices, unlock, autofill, browser, backup, transfer, trash
    var name: String { switch self { case .devices: "设备"; case .unlock: "解锁与主密码"; case .autofill: "自动填充与通行密钥"; case .browser: "浏览器与 SSH"; case .backup: "备份"; case .transfer: "导入与导出"; case .trash: "废纸篓" } }
    var icon: String { switch self { case .devices: "laptopcomputer.and.iphone"; case .unlock: "lock"; case .autofill: "text.cursor"; case .browser: "globe"; case .backup: "externaldrive"; case .transfer: "arrow.left.arrow.right"; case .trash: "trash" } }
    @MainActor @ViewBuilder var view: some View {
        switch self {
        case .devices: DevicesView()
        case .unlock: UnlockSettings()
        case .autofill: AutoFillSettings()
        case .backup: BackupView()
        case .transfer: TransferView()
        case .trash: TrashView()
        case .browser:
            #if os(macOS)
            BrowserSettings()
            #else
            EmptyView()
            #endif
        }
    }
}
extension SyncEngine {
    func summary(_ devices: Int) -> String {
        // 只有这一台时没有可同步的对象，网络状况与用户无关
        if devices < 2, phase != .syncing { return "添加设备，在局域网里直接同步" }
        return switch phase {
        case .syncing: "正在同步…"
        case .done(let d): "上次同步 \(d.formatted(.relative(presentation: .named)))"
        case .failed(let m): m
        case .idle: nearby > 0 ? "附近有 \(nearby) 台在线" : "其他设备不在附近"
        }
    }
}
/// iPad 与 Mac：左边选项目，右边直接显示
struct SettingsSplit: View {
    @EnvironmentObject var app: AppState
    @EnvironmentObject var sync: SyncEngine
    @State private var page = SettingsPage.devices
    var body: some View {
        HStack(spacing: 0) {
            ScrollView {
                VStack(spacing: 2) {
                    ForEach(SettingsPage.allCases.filter { isMac || $0 != .browser }, id: \.self) { p in
                        Button { page = p } label: {
                            HStack(spacing: 10) {
                                Image(systemName: p.icon).frame(width: 24)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(p.name)
                                    if p == .devices { Text(sync.summary(app.devices.count)).font(.system(size: pt(13))).foregroundStyle(Ink.sub).lineLimit(1) }
                                }
                                Spacer(minLength: 0)
                            }
                            .font(.system(size: pt(15), weight: page == p ? .semibold : .medium)).padding(.horizontal, 10).frame(minHeight: ht(p == .devices ? 60 : 46))
                            .background(page == p ? Ink.card : .clear, in: .rect(cornerRadius: rd(14), style: .continuous)).contentShape(.rect)
                        }
                        .buttonStyle(.plain).accessibilityAddTraits(page == p ? .isSelected : [])
                    }
                }
                .padding(10)
            }
            .frame(width: isMac ? 220 : 250)
            Ink.line.frame(width: 1).ignoresSafeArea()
            page.view.id(page).frame(maxWidth: .infinity)
        }
        .background(Ink.bg).foregroundStyle(Ink.text)
    }
}
func deviceIcon(_ p: String?) -> String { p == "mac" ? "laptopcomputer" : p == "ipad" ? "ipad" : p == "cli" ? "terminal" : "iphone" }

struct NavRow: View {
    var title: String, icon: String, trailing = ""
    var body: some View {
        HStack(spacing: 14) {
            Image(systemName: icon).font(.system(size: pt(17), weight: .medium)).frame(width: 24)
            Text(title).font(.system(size: pt(17), weight: .medium))
            Spacer()
            Text(trailing).foregroundStyle(Ink.sub).monospacedDigit()
            Image(systemName: "chevron.right").font(.system(size: pt(13), weight: .semibold)).foregroundStyle(Ink.sub)
        }
        .padding(.horizontal, 18).frame(minHeight: ht(58)).contentShape(.rect)
    }
}
struct Page<C: View>: View {
    var title: String
    @ViewBuilder var content: C
    var body: some View {
        ScrollView { VStack(alignment: isMac ? .leading : .center, spacing: 14) { if isMac { Text(title).font(.system(size: 22, weight: .semibold)).padding(.horizontal, 6).padding(.bottom, 4) }; content }.environment(\.fillButtons, !isMac).padding(20).frame(maxWidth: 620).frame(maxWidth: .infinity) }
            .background(Ink.bg).foregroundStyle(Ink.text).inlineTitle(isMac ? "" : title)
    }
}
struct Note: View {
    var text: String
    init(_ t: String) { text = t }
    var body: some View { Text(text).font(.system(size: pt(14))).foregroundStyle(Ink.sub).lineSpacing(3).frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 6) }
}

// MARK: 设备

struct DevicesView: View {
    @EnvironmentObject var app: AppState
    @EnvironmentObject var sync: SyncEngine
    @State private var pairing = false
    @State private var rejoining = false
    @State private var removing: Device?
    var body: some View {
        Page(title: "设备") {
            VStack(spacing: 0) {
                ForEach(app.devices) { d in
                    HStack(spacing: 14) {
                        Image(systemName: deviceIcon(d.platform)).font(.system(size: pt(20))).frame(width: 30)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(d.name).font(.system(size: pt(17), weight: .semibold))
                            Text(d.me ? "这台设备" : "加入于 \(d.added.date.formatted(date: .abbreviated, time: .omitted))").font(.system(size: pt(14))).foregroundStyle(Ink.sub)
                        }
                        Spacer()
                        if !d.me { Button("移除") { removing = d }.font(.system(size: pt(15), weight: .semibold)).foregroundStyle(Ink.bad).buttonStyle(.plain).frame(minHeight: ht(44)) }
                    }
                    .padding(.horizontal, 18).frame(minHeight: ht(68))
                    if d.id != app.devices.last?.id { Ink.line.frame(height: 1).padding(.leading, 62) }
                }
            }
            .block()
            let row = isMac ? AnyLayout(HStackLayout(spacing: 8)) : AnyLayout(VStackLayout(spacing: 14))
            row {
                Button("添加设备") { pairing = true }.buttonStyle(BigButton())
                if app.devices.count > 1 { Button("立即同步") { sync.syncAll(); app.show(sync.nearby > 0 ? "正在同步" : "附近没有其他设备") }.buttonStyle(BigButton(kind: .quiet)) }
                Button("输入配对码") { rejoining = true }.buttonStyle(BigButton(kind: .quiet))
            }
            Note(app.status.rejoin == true ? "这台设备的数据来自旧副本，已换成新的身份。请在另一台设备上点“添加设备”，再在这里输入配对码。" : "从备份恢复的设备，或提示“不在名册中”时，用配对码重新连接。")
        }
        .sheet(isPresented: $pairing, onDismiss: { sync.cancelPairing() }) { PairSheet() }
        .sheet(isPresented: $rejoining) { JoinView(code: "", done: { rejoining = false; Task { await app.refreshStatus() }; app.show("已重新连接") }).macSheet(440, 320) }
        .confirmationDialog("移除 \(removing?.name ?? "")？", isPresented: Binding(get: { removing != nil }, set: { if !$0 { removing = nil } }), titleVisibility: .visible) {
            Button("移除", role: .destructive) { if let d = removing { Task { _ = await app.act("device_revoke", ["id": d.id]) } } }
        } message: { Text("它将无法再同步，但已经存在那台设备上的内容不会消失。设备丢失时，请同时更换重要账号的密码。") }
    }
}

struct PairSheet: View {
    @EnvironmentObject var app: AppState
    @EnvironmentObject var sync: SyncEngine
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        VStack(spacing: 18) {
            Spacer()
            if let n = sync.justPaired {
                Image(systemName: "checkmark").font(.system(size: pt(40), weight: .semibold)).foregroundStyle(Ink.onBrass).frame(width: 110, height: 110).background(Ink.brass, in: .circle)
                Text("\(n) 已加入").font(.system(size: pt(26), weight: .semibold))
                Spacer()
                Button("完成") { dismiss() }.buttonStyle(BigButton())
            } else if let o = sync.offer {
                QRImage(text: o.uri).frame(width: 210, height: 210)
                Text(o.code).font(.system(size: pt(32), weight: .semibold, design: .monospaced)).lineLimit(1).minimumScaleFactor(0.6).textSelection(.enabled).accessibilityIdentifier("pairCode")
                Text("在新设备上选择「从另一台设备加入」，\n扫码或输入这 12 位。").font(.system(size: pt(16))).foregroundStyle(Ink.sub).multilineTextAlignment(.center)
                TimelineView(.periodic(from: .now, by: 1)) { t in
                    let left = Int(o.expires.date.timeIntervalSince(t.date))
                    if left > 0 { Text("\(left / 60):\(String(format: "%02d", left % 60)) 后失效").font(.system(size: pt(15), weight: .semibold)).monospacedDigit() }
                    else { Button("重新生成") { begin() }.font(.system(size: pt(16), weight: .semibold)).buttonStyle(.plain) }
                }
                Spacer()
            } else { ProgressView(); Spacer() }
        }
        .padding(24).frame(maxWidth: .infinity).macSheet(360, 480).background(Ink.bg).foregroundStyle(Ink.text)
        .task { begin() }
    }
    private func begin() { Task { do { try await sync.beginPairing() } catch { app.fail(error); dismiss() } } }
}

// MARK: 解锁

struct UnlockSettings: View {
    @EnvironmentObject var app: AppState
    @State private var enabling = false
    @State private var changing = false
    @State private var code: String?
    @State private var confirmCode = false
    var body: some View {
        Page(title: "解锁与主密码") {
            VStack(spacing: 0) {
                way("主密码", "", "character.cursor.ibeam", on: true) { Button("更改") { changing = true } }
                Ink.line.frame(height: 1).padding(.leading, 56)
                way(DeviceUnlock.name, DeviceUnlock.enabled ? "已开启" : DeviceUnlock.available ? "未开启" : "这台设备没有录入", DeviceUnlock.icon, on: DeviceUnlock.enabled) {
                    if DeviceUnlock.enabled { Button("关闭") { DeviceUnlock.disable(); app.objectWillChange.send() } } else { Button("开启") { enabling = true }.disabled(!DeviceUnlock.available) }
                }
                Ink.line.frame(height: 1).padding(.leading, 56)
                way("恢复码", app.status.recovery == true ? "已设置" : "未设置", "lifepreserver", on: app.status.recovery == true) {
                    Button(app.status.recovery == true ? "更换" : "创建") { if app.status.recovery == true { confirmCode = true } else { make() } }
                }
            }
            .block()
            VStack(spacing: 0) {
                if isMac {
                    pick("锁定后浏览器与 SSH 仍可用", $app.lockMinutes, [(1, "1 分钟"), (5, "5 分钟"), (15, "15 分钟"), (60, "1 小时")])
                    Ink.line.frame(height: 1).padding(.leading, 18)
                }
                pick("清除剪贴板", $app.clipSeconds, [(30, "30 秒"), (60, "1 分钟"), (180, "3 分钟"), (0, "从不")])
            }
            .block()
        }
        .sheet(isPresented: $enabling) { PasswordSheet(title: "开启\(DeviceUnlock.name)", text: "") { await app.enableDeviceUnlock(password: $0) }.macSheet(400, 240) }
        .sheet(isPresented: $changing) { ChangePassword().macSheet(420, 460) }
        .sheet(item: Binding(get: { code.map { DetailView.Large(text: $0) } }, set: { code = $0?.text })) { RecoveryKit(code: $0.text).macSheet(420, 440, close: false) }
        .confirmationDialog("更换恢复码？", isPresented: $confirmCode, titleVisibility: .visible) { Button("更换") { make() } } message: { Text("旧的恢复码会失效。以前的备份文件仍然需要旧恢复码。") }
    }
    private func make() { Task { _ = await app.perform { code = try await app.core.call("create_recovery"); await app.refreshStatus(); app.sync.changed() } } }
    private func way<B: View>(_ t: String, _ s: String, _ icon: String, on: Bool, @ViewBuilder _ b: () -> B) -> some View {
        HStack(spacing: 14) {
            Image(systemName: icon).font(.system(size: pt(18), weight: .medium)).frame(width: 24).foregroundStyle(on ? Ink.text : Ink.sub)
            VStack(alignment: .leading, spacing: 2) { Text(t).font(.system(size: pt(17), weight: .semibold)); if !s.isEmpty { Text(s).font(.system(size: pt(14))).foregroundStyle(Ink.sub) } }
            Spacer()
            b().font(.system(size: pt(15), weight: .semibold)).buttonStyle(.plain).frame(minHeight: ht(44))
        }
        .padding(.horizontal, 18).frame(minHeight: ht(72))
    }
    private func pick(_ t: String, _ b: Binding<Int>, _ o: [(Int, String)]) -> some View {
        HStack { Text(t); Spacer(); Picker(t, selection: b) { ForEach(o, id: \.0) { Text($0.1).tag($0.0) } }.labelsHidden().tint(Ink.text) }
            .font(.system(size: pt(17))).padding(.leading, 18).padding(.trailing, 6).frame(minHeight: ht(56))
    }
}
struct PasswordSheet: View {
    var title: String, text: String
    var go: (String) async -> Bool
    @EnvironmentObject var app: AppState
    @Environment(\.dismiss) private var dismiss
    @State private var p = ""
    var body: some View {
        FormPage(title: title, text: text) {
            SecretInput(prompt: "主密码", text: $p, submit: run, auto: true)
            Button("继续", action: run).buttonStyle(BigButton()).disabled(p.isEmpty || app.busy)
        }
        .presentationDetents([.medium])
    }
    private func run() { Task { if await go(p) { dismiss() } } }
}
struct ChangePassword: View {
    @EnvironmentObject var app: AppState
    @Environment(\.dismiss) private var dismiss
    @State private var old = ""
    @State private var a = ""
    @State private var b = ""
    var body: some View {
        FormPage(title: "更改主密码", text: "其他设备会在下次同步后使用新密码。以前的备份文件仍然用当时的密码打开。") {
            SecretInput(prompt: "现在的主密码", text: $old, auto: true)
            NewPassword(a: $a, b: $b)
            Button("更改") { Task { if await app.act("change_password", ["old": old, "new": a]) { dismiss(); app.show("主密码已更改") } } }.buttonStyle(BigButton()).disabled(old.isEmpty || !NewPassword.valid(a, b) || app.busy)
        }
    }
}
struct RecoveryKit: View {
    var code: String
    @EnvironmentObject var app: AppState
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        FormPage(title: "恢复码", text: "只显示这一次，请保存好。") {
            let parts = code.split(separator: "-")
            LazyVGrid(columns: Array(repeating: .init(.flexible()), count: 2), spacing: 14) {
                ForEach(parts.indices, id: \.self) { i in Text(parts[i]).font(.system(size: pt(25), weight: .semibold, design: .monospaced)) }
            }
            .foregroundStyle(Ink.onBrass).padding(.vertical, 26).background(Ink.brass, in: .rect(cornerRadius: rd(26), style: .continuous)).accessibilityIdentifier("recoveryCode")
            Button("复制") { app.copy(code, "已复制恢复码") }.buttonStyle(BigButton(kind: .quiet))
            Button("已保存") { dismiss() }.buttonStyle(BigButton())
        }
        .interactiveDismissDisabled()
    }
}

struct AutoFillSettings: View {
    @EnvironmentObject var app: AppState
    @State private var on = false
    var body: some View {
        Page(title: "自动填充") {
            VStack(spacing: 14) {
                Image(systemName: on ? "checkmark" : "text.cursor").font(.system(size: pt(34), weight: .semibold))
                Text(on ? "已开启" : "未开启").font(.system(size: pt(26), weight: .semibold))
            }
            .foregroundStyle(on ? Ink.onBrass : Ink.text).frame(maxWidth: .infinity, minHeight: ht(190)).background(on ? Ink.brass : Ink.card, in: .rect(cornerRadius: rd(28), style: .continuous))
            if isMac, KeysCore.container == nil { Note("这个本机签名版没有系统自动填充权限，浏览器里请用扩展。") }
            else if !on { Button("开启") { Task { if await ASSettingsHelper.requestToTurnOnCredentialProviderExtension() { await refresh() } else { try? await ASSettingsHelper.openCredentialProviderAppSettings() } } }.buttonStyle(BigButton()) }
            if !isMac || KeysCore.container != nil { Button("打开系统设置") { Task { try? await ASSettingsHelper.openCredentialProviderAppSettings() } }.buttonStyle(BigButton(kind: .quiet)) }
        }
        .task { await refresh() }
        .onReceive(Timer.publish(every: 2, on: .main, in: .common).autoconnect()) { _ in Task { await refresh() } }
    }
    private func refresh() async {
        let now = await ASCredentialIdentityStore.shared.state().isEnabled
        if now != on { on = now; if now { await IdentityIndex.update() } }
    }
}

// MARK: 备份与迁移

struct FileDoc: FileDocument {
    static let readableContentTypes: [UTType] = [.data]
    static let writableContentTypes: [UTType] = [.keysBackup, .keysExport, .commaSeparatedText, .json, .data]
    var data: Data
    init(_ d: Data) { data = d }
    init(configuration c: ReadConfiguration) throws { data = c.file.regularFileContents ?? Data() }
    func fileWrapper(configuration: WriteConfiguration) throws -> FileWrapper { .init(regularFileWithContents: data) }
}

struct TransferView: View {
    @EnvironmentObject var app: AppState
    @State private var picking = false
    @State private var encrypted: Data?
    @State private var exporting = false
    @State private var plain: String?
    @State private var file: FileDoc?
    @State private var saving = false
    var body: some View {
        Page(title: "导入与导出") {
            SectionTitle("导入")
            Button { picking = true } label: { NavRow(title: "选择文件", icon: "square.and.arrow.down").block() }.buttonStyle(PressStyle())
            Note("苹果「密码」、Chrome、Edge、Firefox、Bitwarden 的 CSV，1Password 的 1PUX，或 Keys 加密导出。")
            Note("CSV 不含通行密钥。要连通行密钥一起导入，在苹果「密码」里导出到其他 App，再选 Keys。")
            SectionTitle("导出")
            VStack(spacing: 0) {
                Button { exporting = true } label: { NavRow(title: "加密导出", icon: "lock.doc") }.buttonStyle(PressStyle())
                Ink.line.frame(height: 1).padding(.leading, 56)
                Button { plain = "csv" } label: { NavRow(title: "CSV（仅登录）", icon: "tablecells") }.buttonStyle(PressStyle())
                Ink.line.frame(height: 1).padding(.leading, 56)
                Button { plain = "json" } label: { NavRow(title: "JSON（全部内容）", icon: "curlybraces") }.buttonStyle(PressStyle())
            }
            .block()
            Note("只有加密导出包含通行密钥和附件。")
        }
        .fileImporter(isPresented: $picking, allowedContentTypes: [.keysExport, .commaSeparatedText, .data]) { r in
            guard case .success(let u) = r else { return }
            guard let d = readFile(u) else { return app.show("无法读取这个文件", bad: true) }
            if d.starts(with: Data("KEYS-EXPORT".utf8)) { encrypted = d; return }
            if d.starts(with: Data("KEYS-BACKUP".utf8)) { return app.show("这是整库备份，请在新设备的首次使用界面选择「从备份恢复」", bad: true) }
            Task { report(await app.importing("import", ["data": d.base64EncodedString()])) }
        }
        .sheet(item: Binding(get: { encrypted.map { Blob(data: $0) } }, set: { encrypted = $0?.data })) { ImportSheet(data: $0.data, done: report).macSheet(400, 280) }
        .sheet(isPresented: $exporting) { ExportSheet(ids: []).macSheet(420, 340) }
        .sheet(item: Binding(get: { plain.map { DetailView.Large(text: $0) } }, set: { plain = $0?.text })) { k in
            PasswordSheet(title: "导出明文", text: "导出的文件没有加密，任何拿到它的人都能看到密码。用完请立即删除。" + (k.text == "csv" ? "CSV 不包含通行密钥。" : "")) { p in
                await app.perform {
                    try await app.core.run("verify", ["password": p])
                    let s: String = try await app.core.call("export", ["format": k.text])
                    file = FileDoc(Data(base64Encoded: s)!)
                    kind = k.text
                    Task { try? await Task.sleep(for: .seconds(0.6)); saving = true }
                }
            }
            .macSheet(420, 300)
        }
        .fileExporter(isPresented: $saving, document: file, contentType: kind == "csv" ? .commaSeparatedText : .json, defaultFilename: "Keys 明文导出") { _ in file = nil }
    }
    @State private var kind = "csv"
    struct Blob: Identifiable { var data: Data; var id: Int { data.hashValue } }
    private func report(_ r: Imported?) { if let r { app.show(r.text) } }
}
struct ImportSheet: View {
    var data: Data, done: (Imported?) -> Void
    @EnvironmentObject var app: AppState
    @Environment(\.dismiss) private var dismiss
    @State private var info: ExportInfo?
    @State private var p = ""
    var body: some View {
        FormPage(title: "导入 \(info?.items ?? 0) 个条目", text: (info?.passkeys ?? 0) > 0 ? "其中有 \(info!.passkeys) 个通行密钥。输入导出时设置的密码。" : "输入导出时设置的密码。") {
            SecretInput(prompt: "导出密码", text: $p, submit: go, auto: true)
            Button("导入", action: go).buttonStyle(BigButton()).disabled(p.isEmpty || app.busy)
        }
        .task { info = try? await app.core.call("portable_inspect", ["data": data.base64EncodedString()]) }
    }
    private func go() { Task { if let r = await app.importing("portable_import", ["data": data.base64EncodedString(), "password": p]) { dismiss(); done(r) } } }
}
struct ExportSheet: View {
    var ids: [String]
    @EnvironmentObject var app: AppState
    @Environment(\.dismiss) private var dismiss
    @State private var a = ""
    @State private var b = ""
    @State private var file: FileDoc?
    @State private var saving = false
    var body: some View {
        FormPage(title: "加密导出", text: "给这个文件单独设一个密码。") {
            SecretInput(prompt: "导出密码（至少 8 位）", text: $a, auto: true)
            SecretInput(prompt: "再输入一次", text: $b)
            Button("导出") { Task { _ = await app.perform { let s: String = try await app.core.call("portable_export", ["password": a, "ids": ids]); file = FileDoc(Data(base64Encoded: s)!); saving = true } } }
                .buttonStyle(BigButton()).disabled(!NewPassword.valid(a, b) || app.busy)
        }
        .fileExporter(isPresented: $saving, document: file, contentType: .keysExport, defaultFilename: "Keys 导出") { if case .success = $0 { dismiss(); app.show("已导出") } }
    }
}

struct TrashView: View {
    @EnvironmentObject var app: AppState
    @State private var emptying = false
    private var list: [Summary] { app.items.filter { $0.trashed != nil }.sorted { $0.updated > $1.updated } }
    var body: some View {
        ScrollView {
            LazyVStack(spacing: 0) {
                ForEach(list) { ItemRow(item: $0) }
                if list.isEmpty { Empty(icon: "trash", title: "空的") }
            }
            .frame(maxWidth: 700).frame(maxWidth: .infinity)
        }
        .background(Ink.bg).foregroundStyle(Ink.text).inlineTitle(isMac ? "" : "废纸篓")
        #if os(macOS)
        .macBar("废纸篓") { if !list.isEmpty { Button("清空") { emptying = true } } }
        #else
        .toolbar { if !list.isEmpty { ToolbarItem(placement: .primaryAction) { Button("清空") { emptying = true } } } }
        #endif
        .confirmationDialog("永久删除 \(list.count) 个条目？", isPresented: $emptying, titleVisibility: .visible) { Button("永久删除", role: .destructive) { let ids = list.map(\.id); Task { await app.purge(ids) } } } message: { Text("会从所有同步的设备上删除，无法恢复。") }
    }
}
