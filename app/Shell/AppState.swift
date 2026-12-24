import LocalAuthentication
import SwiftUI

struct Toast: Equatable { var text: String; var bad = false; var id = UUID() }

@MainActor
final class AppState: ObservableObject {
    let core = KeysCore.shared
    let sync = SyncEngine()

    @Published var status = Status(state: "loading")
    @Published var items: [Summary] = []
    @Published var devices: [Device] = []
    static let shared = AppState()
    @Published var templates: [Template] = []
    @Published var toast: Toast?
    @Published var busy = false
    @Published var offerBiometrics = false
    /// 每次内容变化加一，详情页据此重新读取
    @Published var revision = 0

    @AppStorage("lockMinutes") var lockMinutes = 5
    @AppStorage("clipSeconds") var clipSeconds = 60
    @AppStorage("autoBackup") var autoBackup = true

    /// 正在编辑的内容，锁定前由编辑页交出来
    var editing: (() -> Draft?)?
    /// 解锁后接着写
    @Published var resume: Draft?
    /// 系统转来的验证码链接，解锁后处理
    @Published var otpLink: OtpLink?
    /// Mac：正在把扩展拖进浏览器之类的步骤，离开窗口是操作的一部分
    var holdUntil: Date?

    private var toastTask: Task<Void, Never>?

    var unlocked: Bool { status.state == "unlocked" }

    init() {
        sync.onReceived = { [weak self] in Task { await self?.reload() } }
    }
    func boot() async {
        templates = (try? await core.call("templates")) ?? []
        await refreshStatus()
    }
    func refreshStatus() async {
        do {
            var s: Status = try await core.call("status")
            if veiled, s.state == "unlocked" { s.state = "locked" }
            status = s
        } catch { fail(error) }
    }

    // MARK: 开锁与上锁

    func perform(_ work: () async throws -> Void) async -> Bool {
        busy = true
        defer { busy = false }
        do { try await work(); return true } catch { fail(error); return false }
    }
    private func entered(_ s: Status) async {
        closing?.cancel()
        closing = nil
        veiled = false
        // 内容先备好再换页，不闪空列表
        if let l: [Summary] = try? await core.call("list") { items = l }
        status = s
        await reload()
        sync.start()
        if s.rejoin == true { show("这台设备的数据来自旧副本，请到「我的 → 设备」用配对码重新连接", bad: true) }
        struct Taken: Decodable { var draft: Draft? }
        if let t: Taken = try? await core.call("draft_take"), let d = t.draft { resume = d }
        #if os(macOS)
        // 等指纹时可能已经切走了
        Task { try? await Task.sleep(for: .seconds(1.5)); if !NSApp.isActive { leave() } }
        #endif
        Task {
            // 备份要占用核心，别和刚解锁的操作抢
            try? await Task.sleep(for: .seconds(3))
            guard unlocked else { return }
            await BackupStore.shared.load()
            if autoBackup, !items.isEmpty { await BackupStore.shared.run(auto: true) }
        }
    }
    func create(password: String) async {
        _ = await perform {
            await entered(try await core.call("create", ["password": password, "name": Platform.deviceName, "platform": Platform.name]))
            offerBiometrics = DeviceUnlock.available
        }
    }
    func unlock(password: String) async -> Bool {
        await perform { await entered(try await core.call("unlock", ["password": password])) }
    }
    private var asking = false
    func unlockWithDevice() async {
        guard DeviceUnlock.enabled, !asking, !unlocked else { return }
        askOnReturn = false
        asking = true
        defer { asking = false }
        do {
            let vk = try await DeviceUnlock.open(reason: "解锁你的保险库")
            await entered(try await core.call("unlock_key", ["key": vk.base64EncodedString()]))
        } catch let e as KeysError {
            fail(e)
        } catch let e as NSError where e.domain == "com.apple.LocalAuthentication" {
            // 用户取消或识别失败：安静地回到主密码
            if [LAError.biometryNotEnrolled.rawValue, LAError.biometryLockout.rawValue, LAError.biometryNotAvailable.rawValue].contains(e.code) { show("\(DeviceUnlock.name)现在不可用，请用主密码", bad: true) }
        } catch {
            // 面容已变更或系统重装，硬件封装永久失效
            DeviceUnlock.disable()
            objectWillChange.send()
            show("设备解锁已失效，请用主密码打开后重新开启", bad: true)
        }
    }
    func recover(code: String, password: String) async -> Bool {
        await perform { await entered(try await core.call("unlock_recovery", ["code": code, "password": password])) }
    }
    func enableDeviceUnlock(password: String?) async -> Bool {
        await perform {
            let key: String = password == nil ? try await core.call("session_key") : try await core.call("export_key", ["password": password])
            do { try DeviceUnlock.enable(vaultKey: Data(base64Encoded: key)!) } catch { throw KeysError(code: "enclave", msg: "安全隔区没有接受这次封装：\(error.localizedDescription)") }
            objectWillChange.send()
        }
    }
    /// 回到前台时要不要自动弹面容或指纹。亲手锁定、或刚取消过，就等用户自己点
    private(set) var askOnReturn = true
    /// 界面已锁，核心还开着片刻：iOS 用来写完备份和同步，Mac 还供浏览器扩展与 SSH 使用
    private var veiled = false
    private var closing: Task<Void, Never>?
    private var sealing: Task<Void, Never>?

    private func veil() {
        if let d = editing?() { sealing = Task { try? await core.run("draft_put", ["draft": d.json]) } }
        editing = nil
        resume = nil
        askOnReturn = true
        items = []; devices = []
        SiteIcons.shared.clear()
        status.state = "locked"
    }
    func lock(byHand: Bool = false) {
        veil()
        askOnReturn = !byHand
        close()
    }
    private func close() {
        closing?.cancel()
        closing = nil
        veiled = false
        sync.stop()
        let s = sealing
        sealing = nil
        Task { await s?.value; try? await core.run("lock"); await refreshStatus() }
    }
    /// 离开焦点：iOS 退到后台，Mac 切到别的 App
    func leave() {
        guard !asking else { return }
        guard unlocked else { askOnReturn = true; return }
        #if os(macOS)
        if let until = [holdUntil, sync.offer?.expires.date].compactMap({ $0 }).max(), until > .now {
            Task { try? await Task.sleep(until: .now + .seconds(until.timeIntervalSinceNow + 1)); if !NSApp.isActive { leave() } }
            return
        }
        #endif
        veil()
        veiled = true
        #if os(macOS)
        closing = Task {
            try? await Task.sleep(for: .seconds(max(1, lockMinutes) * 60))
            if !Task.isCancelled, veiled { closing = nil; close() }
        }
        #else
        Platform.inBackground(expired: { [self] in if veiled { let _: Nothing? = try? core.callSync("lock"); close() } }) { [self] in
            await sealing?.value
            await sync.flush()
            if autoBackup { await BackupStore.shared.run(auto: true) }
            if veiled { close(); await core.settle() }
        }
        #endif
    }
    func back() async {
        guard unlocked else { return await askIfNeeded() }
        // 自动填充扩展可能刚存过东西
        if (try? await core.call("refresh", as: Bool.self)) == true { await reload(); sync.changed() } else { sync.syncAll() }
    }
    func askIfNeeded() async {
        if status.state == "locked", askOnReturn, Platform.isActive { await unlockWithDevice() }
    }
    func joined() async {
        await refreshStatus()
        guard unlocked else { return }
        await entered(status)
        offerBiometrics = DeviceUnlock.available && !DeviceUnlock.enabled
    }
    func restore(_ data: Data, secret: String, recovery: Bool) async -> Bool {
        await perform {
            await entered(try await core.call("restore", ["data": data.base64EncodedString(), "secret": secret, "recovery": recovery, "name": Platform.deviceName, "platform": Platform.name]))
            offerBiometrics = DeviceUnlock.available
        }
    }
    func erase() async {
        sync.stop()
        DeviceUnlock.disable()
        Task { await IdentityIndex.clear() }
        _ = await perform { try await core.run("erase") }
        items = []
        await refreshStatus()
    }

    // MARK: 内容

    func reload() async {
        guard unlocked else { return }
        do {
            items = try await core.call("list")
            devices = try await core.call("devices")
            revision += 1
            Task { await IdentityIndex.update() } // 系统服务可能迟迟不回调，不能拖住保存和同步
        } catch let e as KeysError where e.code == "locked" {
            status.state = "locked"
        } catch { fail(error) }
    }
    private func wrote() async { await reload(); sync.changed() }

    func item(_ id: String) async -> Loaded? { try? await core.call("get", ["id": id]) }

    @discardableResult
    func save(_ item: Item) async -> String? {
        var id: String?
        _ = await perform { id = try await core.call("save", ["item": item.json]) }
        if id != nil { await wrote() }
        return id
    }
    func edit(_ id: String, _ change: (inout Item) -> Void) async {
        guard var i = await item(id)?.item else { return }
        change(&i)
        await save(i)
    }
    func trash(_ id: String) async {
        await edit(id) { $0.trashed = UInt64(Date.now.timeIntervalSince1970 * 1000); $0.favorite = nil }
        show("已移到废纸篓")
    }
    func purge(_ ids: [String]) async {
        if await perform({ for id in ids { try await core.run("purge", ["id": id]) } }) { await wrote() }
    }
    func act(_ op: String, _ args: [String: Any?]) async -> Bool {
        let ok = await perform { try await core.run(op, args) }
        if ok { await wrote() }
        return ok
    }
    func importing(_ op: String, _ args: [String: Any?]) async -> Imported? {
        var r: Imported?
        _ = await perform { r = try await core.call(op, args) }
        if r != nil { await wrote() }
        return r
    }

    func template(_ kind: String) -> Template? { templates.first { $0.id == kind } }
    func tile(_ s: Summary, _ size: CGFloat = 46) -> Tile { Tile(title: s.title, kind: s.kind, icon: icon(s.kind), size: size, site: s.url, symbol: s.icon ?? "", tint: s.color ?? "") }
    func icon(_ kind: String) -> String { template(kind)?.icon ?? "questionmark" }

    /// 列表的分类：有内容的类别，外加「通行密钥」
    var categories: [Template] {
        var all = templates
        all.insert(.init(id: "passkey", name: "通行密钥", icon: "person.badge.key", fields: []), at: min(2, all.count))
        return all.filter { t in visible.contains { $0.isIn(t.id) } }
    }
    var visible: [Summary] {
        items.filter { $0.trashed == nil }
            .sorted { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
    }

    // MARK: 提示

    func copy(_ s: String, _ what: String = "已复制") {
        Platform.copy(s, seconds: clipSeconds)
        Platform.haptic()
        show(clipSeconds > 0 ? "\(what)，\(clipSeconds) 秒后清除" : what)
    }
    func receive(otp u: URL) async {
        guard let l = OtpLink(u.absoluteString) else { return }
        do { let _: Totp = try await core.call("totp", ["secret": l.url]) } catch { return fail(error) }
        otpLink = l
        if !unlocked { show(status.state == "empty" ? "新建保险库后添加验证码" : "解锁后添加验证码") }
    }
    func copyMain(_ s: Summary) async {
        guard let i = await item(s.id)?.item else { return }
        let id = s.kind == "card" ? "number" : s.kind == "ssh" ? "public_key" : s.kind == "email" ? "username" : "password"
        let v = i.value(id)
        if v.isEmpty, let o = i.fields.first(where: { $0.kind == "otp" && !$0.value.isEmpty }) {
            do { let t: Totp = try await core.call("totp", ["secret": o.value]); copy(t.code, "已复制验证码") } catch { fail(error) }
            return
        }
        if !v.isEmpty { copy(v, id == "number" ? "已复制卡号" : id == "public_key" ? "已复制公钥" : id == "username" ? "已复制邮箱" : "已复制密码") }
        else if !i.value("username").isEmpty { copy(i.value("username"), "已复制用户名") }
        else { show("没有可复制的内容") }
    }
    func show(_ t: String, bad: Bool = false) {
        toastTask?.cancel()
        withAnimation(.quick) { toast = Toast(text: t, bad: bad) }
        toastTask = Task {
            try? await Task.sleep(for: .seconds(bad ? 4 : 2.2))
            if !Task.isCancelled { withAnimation(.quick) { toast = nil } }
        }
    }
    func fail(_ e: Error) { show(e.localizedDescription, bad: true) }
}
