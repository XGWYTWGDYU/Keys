import AppKit
import LocalAuthentication
import SwiftUI

/// 浏览器扩展和 SSH 不该依赖窗口：App 一启动就开始服务
final class MacLaunch: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_: Notification) {
        MacServices.shared.start(.shared)
        Task { await AppState.shared.boot() }
    }
    /// 关掉窗口后继续在后台运行，浏览器扩展和 SSH 才不会断
    func applicationShouldTerminateAfterLastWindowClosed(_: NSApplication) -> Bool { false }
}

/// 只在 macOS 上有的能力：浏览器桥、SSH agent，以及它们需要的确认。
@MainActor
final class MacServices: ObservableObject {
    static let shared = MacServices()
    struct Prompt: Identifiable, Equatable {
        enum Kind: Equatable { case code(String), approve(String, title: String, detail: String) }
        var id = UUID()
        var kind: Kind
    }
    @Published var prompt: Prompt?
    private var queue: [Prompt] = []
    private weak var app: AppState?
    private var started = false
    private var service: GeneratorService?

    static var container: URL { KeysCore.container ?? KeysCore.directory }
    static var agentPath: String { container.appending(path: "agent.sock").path }

    func start(_ app: AppState) {
        guard !started else { return }
        started = true
        self.app = app
        do { try BrowserExtension.refresh() } catch { app.fail(error) }
        app.core.onEvent = { [weak self] e in self?.handle(e) }
        app.core.listen()
        service = GeneratorService(app)
        NSApp.servicesProvider = service
        NSUpdateDynamicServices()
        Task {
            do {
                try await app.core.run("serve_bridge", ["path": Self.container.appending(path: "b.sock").path])
                try await app.core.run("serve_agent", ["path": Self.agentPath])
            } catch { app.fail(error) }
        }
        // 不挂在窗口上：窗口关了，切走也要锁
        let n = NotificationCenter.default
        n.addObserver(forName: NSApplication.didResignActiveNotification, object: nil, queue: .main) { _ in MainActor.assumeIsolated { app.leave() } }
        n.addObserver(forName: NSApplication.didBecomeActiveNotification, object: nil, queue: .main) { _ in Task { @MainActor in await app.back() } }
        let c = NSWorkspace.shared.notificationCenter
        for n in [NSWorkspace.willSleepNotification, NSWorkspace.sessionDidResignActiveNotification] {
            c.addObserver(forName: n, object: nil, queue: .main) { _ in Task { @MainActor in app.lock() } }
        }
    }
    private func handle(_ e: [String: Any]) {
        let s = { (k: String) in e[k] as? String ?? "" }
        switch s("event") {
        case "unlock": bringForward(); Task { await app?.unlockWithDevice() }
        case "locked": app?.lock(byHand: true)
        case "changed": Task { await app?.reload(); app?.sync.changed() }
        case "bridge_code": push(.init(kind: .code(s("code"))))
        case "bridge_paired": if case .code = prompt?.kind { next() }; app?.show("浏览器已连接")
        case "approval":
            let t = switch s("kind") { case "ssh": "使用 SSH 密钥「\(s("title"))」"; case "passkey_create": "为 \(s("title")) 创建通行密钥"; default: "用通行密钥登录 \(s("title"))" }
            push(.init(kind: .approve(s("id"), title: t, detail: s("detail"))))
        default: break
        }
    }
    private func bringForward() {
        NSApp.activate()
        if let w = NSApp.windows.first(where: { $0.canBecomeMain }) { w.makeKeyAndOrderFront(nil) }
        else { NSWorkspace.shared.openApplication(at: Bundle.main.bundleURL, configuration: .init(), completionHandler: nil) } // 窗口关了：重新开一个
    }
    private func push(_ p: Prompt) { bringForward(); if prompt == nil { prompt = p } else { queue.append(p) } }
    func next() { prompt = queue.isEmpty ? nil : queue.removeFirst() }

    private var asking: LAContext?
    func answer(_ id: String, allow: Bool) async {
        asking?.invalidate()
        var ok = allow
        if allow {
            let c = LAContext()
            asking = c
            ok = (try? await c.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: "确认这次使用")) ?? false
        }
        // 等指纹时可能已经点了拒绝：迟到的结果不能影响下一个请求
        guard case .approve(id, _, _) = prompt?.kind else { return }
        asking = nil
        next()
        try? await app?.core.run("approval", ["id": id, "allow": ok])
    }
}

struct MacPrompt: View {
    var prompt: MacServices.Prompt
    @EnvironmentObject var mac: MacServices
    var body: some View {
        VStack(spacing: 16) {
            switch prompt.kind {
            case .code(let c):
                Text("在浏览器扩展里输入").font(.system(size: pt(18), weight: .semibold))
                Text(c.prefix(3) + " " + c.suffix(3)).font(.system(size: pt(44), weight: .semibold, design: .monospaced))
                Button("取消") { mac.next() }.buttonStyle(BigButton(kind: .quiet))
            case .approve(let id, let title, let detail):
                KeyLogo().foregroundStyle(Ink.onBrass).frame(width: 20, height: ht(40)).frame(width: ht(76), height: ht(76)).background(Ink.brass, in: .rect(cornerRadius: rd(22), style: .continuous))
                Text(title).font(.system(size: pt(20), weight: .semibold)).multilineTextAlignment(.center)
                Text(detail).font(.system(size: pt(13), design: .monospaced)).foregroundStyle(Ink.sub).lineLimit(2)
                HStack {
                    Button("拒绝") { Task { await mac.answer(id, allow: false) } }.buttonStyle(BigButton(kind: .quiet)).keyboardShortcut(.cancelAction)
                    Button("允许") { Task { await mac.answer(id, allow: true) } }.buttonStyle(BigButton()).keyboardShortcut(.defaultAction)
                }
            }
        }
        .padding(28).frame(width: 380).background(Ink.bg).foregroundStyle(Ink.text).interactiveDismissDisabled()
    }
}
