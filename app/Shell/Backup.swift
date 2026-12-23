import SwiftUI

/// 备份是加密的普通文件，每处只留这台设备最近的 10 份。
@MainActor
final class BackupStore: ObservableObject {
    static let shared = BackupStore()
    enum Place: String, CaseIterable, Codable { case local, icloud, folder, smb
        var name: String { switch self { case .local: "这台设备"; case .icloud: "iCloud 云盘"; case .folder: "文件夹"; case .smb: "SMB 服务器" } }
        var icon: String { switch self { case .local: Platform.name == "mac" ? "laptopcomputer" : Platform.name == "ipad" ? "ipad" : "iphone"; case .icloud: "icloud"; case .folder: "folder"; case .smb: "server.rack" } }
        static var here: [Place] { isMac ? allCases : [.local, .icloud, .smb] }
    }
    struct Record: Codable { var at: Date?; var vault: String?; var error: String? }

    @Published private(set) var records: [Place: Record]
    @Published private(set) var running = false
    @Published private(set) var smb = SMB()
    @Published private(set) var icloud = UserDefaults.standard.bool(forKey: "backup.icloud")
    @Published private(set) var folderName = UserDefaults.standard.string(forKey: "backupFolderName")
    struct SMB: Codable, Equatable { var url = "", user = "" }

    private let core = KeysCore.shared
    private let d = UserDefaults.standard
    private init() {
        records = d.data(forKey: "backup.records").flatMap { try? JSONDecoder().decode([Place: Record].self, from: $0) } ?? [:]
    }
    func load() async { smb = (try? await core.call("smb_get")) ?? SMB() }

    func on(_ p: Place) -> Bool {
        switch p { case .local: true; case .icloud: icloud; case .folder: isMac && folderName != nil; case .smb: !smb.url.isEmpty }
    }

    // MARK: 设置

    func setICloud(_ on: Bool) async throws {
        if on, await Task.detached(operation: { Self.cloudFolder() }).value == nil { throw KeysError(code: "icloud", msg: "没有可用的 iCloud 云盘，请先在系统设置里登录并打开") }
        icloud = on
        d.set(on, forKey: "backup.icloud")
        forget(.icloud)
    }
    func setFolder(_ u: URL?) throws {
        d.set(try u?.bookmarkData(), forKey: "backupFolder")
        d.set(u?.lastPathComponent, forKey: "backupFolderName")
        folderName = u?.lastPathComponent
        forget(.folder)
    }
    func setSMB(url: String, user: String, password: String) async throws {
        try await core.runApart("smb_set", ["url": url, "user": user, "password": password])
        await load()
        forget(.smb)
    }
    func clearSMB() async throws { try await core.run("smb_clear"); await load(); forget(.smb) }
    private func forget(_ p: Place) { records[p] = nil; store() }
    private func store() { d.set(try? JSONEncoder().encode(records), forKey: "backup.records") }

    // MARK: 备份

    /// 自动备份：每处每天最多一次，失败的下次再试。返回没存上的位置
    @discardableResult
    func run(auto: Bool = false) async -> [Place] {
        guard !running, let s: Status = try? await core.call("status"), s.state == "unlocked", let vault = s.vault_id, let me = s.device_id else { return [] }
        running = true
        defer { running = false }
        await load()
        let due = Place.here.filter { p in
            guard on(p) else { return false }
            guard auto, let r = records[p], r.vault == vault, let at = r.at else { return true }
            return Date.now.timeIntervalSince(at) > 86400
        }
        guard !due.isEmpty else { return [] }
        let b64: String
        do { b64 = try await core.call("backup") } catch {
            for p in due { records[p, default: .init()].error = error.localizedDescription }
            return due
        }
        let f = DateFormatter()
        f.locale = Locale(identifier: "en_US_POSIX")
        f.dateFormat = "yyyy-MM-dd HHmm"
        let device = String(Platform.deviceName.map { "/\\:*?\"<>|".contains($0) ? "-" : $0 })
        // 两台都叫“iPhone”也不会互相覆盖或清理；换了保险库，旧库的备份同样不会被清掉
        let mine = " \(device) \(me.prefix(6)).keysbackup", name = "Keys \(f.string(from: .now))\(mine)"
        var failed: [Place] = []
        for p in due {
            do {
                switch p {
                case .smb: try await core.runApart("smb_put", ["name": name, "mine": mine, "data": b64])
                default: try await Task.detached { try Self.write(Data(base64Encoded: b64)!, to: p, name, mine) }.value
                }
                records[p] = Record(at: .now, vault: vault)
            } catch {
                records[p, default: .init()].error = error.localizedDescription
                failed.append(p)
            }
            store()
        }
        return failed
    }

    private nonisolated static func write(_ data: Data, to p: Place, _ name: String, _ mine: String) throws {
        let fm = FileManager.default
        let dir: URL
        switch p {
        case .icloud:
            guard let u = cloudFolder() else { throw KeysError(code: "icloud", msg: "iCloud 云盘不可用") }
            dir = u
        case .folder:
            var stale = false
            guard let mark = UserDefaults.standard.data(forKey: "backupFolder"), let u = try? URL(resolvingBookmarkData: mark, bookmarkDataIsStale: &stale), fm.fileExists(atPath: u.path) else { throw KeysError(code: "folder", msg: "找不到这个文件夹") }
            dir = u
        default: dir = localFolder
        }
        try fm.createDirectory(at: dir, withIntermediateDirectories: true)
        try data.write(to: dir.appending(path: name), options: .atomic)
        // 只清理自己写的，不碰别的设备和别的文件
        let old = try fm.contentsOfDirectory(atPath: dir.path).filter { $0.hasPrefix("Keys ") && $0.hasSuffix(mine) }.sorted(by: >)
        for n in old.dropFirst(10) { try? fm.removeItem(at: dir.appending(path: n)) }
    }
    nonisolated static var localFolder: URL { FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0].appending(path: "Keys 备份", directoryHint: .isDirectory) }
    /// 可能要等系统准备好，别在主线程调用
    private nonisolated static func cloudFolder() -> URL? {
        if let u = FileManager.default.url(forUbiquityContainerIdentifier: nil) { return u.appending(path: "Documents", directoryHint: .isDirectory) }
        #if os(macOS)
        // 本机签名版没有自己的 iCloud 容器，直接放进云盘
        let u = FileManager.default.homeDirectoryForCurrentUser.appending(path: "Library/Mobile Documents/com~apple~CloudDocs", directoryHint: .isDirectory)
        if FileManager.default.fileExists(atPath: u.path) { return u.appending(path: "Keys 备份", directoryHint: .isDirectory) }
        #endif
        return nil
    }
}

struct BackupView: View {
    @EnvironmentObject var app: AppState
    @ObservedObject private var store = BackupStore.shared
    @State private var picking = false
    @State private var editing = false
    @State private var checking = false
    var body: some View {
        Page(title: "备份") {
            Button(store.running ? "正在备份…" : "立即备份") {
                Task {
                    let bad = await store.run()
                    app.show(bad.isEmpty ? "备份完成" : "没存上：\(bad.map(\.name).joined(separator: "、"))", bad: !bad.isEmpty)
                }
            }
            .buttonStyle(BigButton(kind: .brass)).disabled(store.running)
            SwitchRow(title: "每天自动备份", on: $app.autoBackup).block()
            SectionTitle("存到")
            VStack(spacing: 0) {
                ForEach(BackupStore.Place.here, id: \.self) { p in
                    row(p)
                    if p != BackupStore.Place.here.last { Ink.line.frame(height: 1).padding(.leading, 56) }
                }
            }
            .block()
            Note("每处保留最近 10 份。恢复时用备份当时的主密码或恢复码打开。")
        }
        .task { await store.load() }
        .sheet(isPresented: $editing) { SMBSheet(url: store.smb.url, user: store.smb.user, saved: store.on(.smb)).macSheet(420, 360) }
        #if os(macOS)
        .fileImporter(isPresented: $picking, allowedContentTypes: [.folder]) { r in
            if case .success(let u) = r { do { try store.setFolder(u) } catch { app.fail(error) } }
        }
        #endif
    }
    private func row(_ p: BackupStore.Place) -> some View {
        let r = store.records[p]
        return HStack(spacing: 14) {
            Image(systemName: p.icon).font(.system(size: pt(18), weight: .medium)).frame(width: 24).foregroundStyle(store.on(p) ? Ink.text : Ink.sub)
            VStack(alignment: .leading, spacing: 2) {
                Text(p.name).font(.system(size: pt(17), weight: .semibold))
                let s = status(p, r)
                if !s.isEmpty { Text(s).font(.system(size: pt(14))).foregroundStyle(store.on(p) && r?.error != nil ? Ink.bad : Ink.sub).lineLimit(2) }
            }
            Spacer()
            Group {
                switch p {
                case .local: EmptyView()
                case .icloud:
                    Button(store.icloud ? "关闭" : "开启") { checking = true; Task { do { try await store.setICloud(!store.icloud) } catch { app.fail(error) }; checking = false } }.disabled(checking)
                case .folder:
                    if store.on(.folder) { Button("关闭") { try? store.setFolder(nil) } }
                    Button(store.on(.folder) ? "更改" : "选择") { picking = true }
                case .smb: Button(store.on(.smb) ? "更改" : "设置") { editing = true }
                }
            }
            .font(.system(size: pt(15), weight: .semibold)).buttonStyle(.plain).frame(minHeight: ht(44))
        }
        .padding(.horizontal, 18).frame(minHeight: ht(72))
    }
    private func status(_ p: BackupStore.Place, _ r: BackupStore.Record?) -> String {
        guard store.on(p) else { return "" }
        let place = p == .folder ? store.folderName ?? "" : p == .smb ? store.smb.url : ""
        let when = r?.error ?? r?.at.map { "上次 \($0.formatted(.relative(presentation: .named)))" } ?? "还没有备份"
        return place.isEmpty ? when : "\(place) · \(when)"
    }
}

struct SMBSheet: View {
    @State var url: String
    @State var user: String
    var saved: Bool
    @EnvironmentObject var app: AppState
    @Environment(\.dismiss) private var dismiss
    @State private var password = ""
    @State private var busy = false
    var body: some View {
        FormPage(title: "SMB 服务器") {
            Input(prompt: "smb://服务器/共享/文件夹", text: $url, kind: "url")
            Input(prompt: "用户名", text: $user)
            SecretInput(prompt: saved ? "密码（不改就留空）" : "密码", text: $password, submit: save)
            Button(busy ? "正在连接…" : "连接并保存", action: save).buttonStyle(BigButton()).disabled(busy || url.isEmpty || user.isEmpty || (!saved && password.isEmpty))
            if saved { Button("停用") { Task { do { try await BackupStore.shared.clearSMB(); dismiss() } catch { app.fail(error) } } }.buttonStyle(BigButton(kind: .quiet)).disabled(busy) }
        }
    }
    private func save() {
        guard !busy, !url.isEmpty, !user.isEmpty else { return }
        busy = true
        Task {
            do { try await BackupStore.shared.setSMB(url: url, user: user, password: password); dismiss(); app.show("已连接") } catch { app.fail(error) }
            busy = false
        }
    }
}
