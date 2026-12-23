import AuthenticationServices
import SwiftUI

@main
struct KeysApp: App {
    @StateObject private var app = AppState.shared
    @Environment(\.scenePhase) private var phase
    #if os(macOS)
    @StateObject private var mac = MacServices.shared
    @NSApplicationDelegateAdaptor private var launch: MacLaunch
    #endif

    var body: some Scene {
        WindowGroup {
            RootView()
                .environmentObject(app)
                .environmentObject(app.sync)
                .tint(Ink.text)
                .task { await app.boot() }
                .onChange(of: phase) { _, p in
                    #if os(iOS)
                    if p == .background { app.leave() }
                    if p == .active { Task { await app.back() } }
                    #endif
                }
            #if os(macOS)
                .onReceive(NotificationCenter.default.publisher(for: NSApplication.didResignActiveNotification)) { _ in app.leave() }
                .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in Task { await app.back() } }
                .frame(minWidth: 860, minHeight: ht(560))
                .environmentObject(mac)
                .sheet(item: $mac.prompt) { MacPrompt(prompt: $0).environmentObject(mac) }
            #endif
        }
        #if os(macOS)
        .windowStyle(.hiddenTitleBar)
        .commands {
            CommandGroup(after: .appSettings) { Button("锁定") { app.lock(byHand: true) }.keyboardShortcut("l", modifiers: [.command, .shift]) }
        }
        #endif
        #if os(macOS)
        MenuBarExtra("Keys", systemImage: "key.fill") {
            QuickAccess().environmentObject(app).frame(width: 340, height: 440)
        }
        .menuBarExtraStyle(.window)
        #endif
    }
}

struct RootView: View {
    @EnvironmentObject var app: AppState
    @Environment(\.horizontalSizeClass) private var width
    @State private var pendingImport: [Item]?
    @State private var link: URL?

    var body: some View {
        ZStack {
            Ink.bg.ignoresSafeArea()
            switch app.status.state {
            case "loading": EmptyView()
            case "empty": OnboardingView(link: $link).transition(.opacity)
            case "locked": UnlockView().transition(.opacity)
            default:
                main
                    .transition(.opacity)
                    .sheet(isPresented: $app.offerBiometrics) { BiometricOffer() }
                    .sheet(item: $app.resume) { d in
                        NavigationStack { EditView(item: d.item, isNew: d.isNew, restored: d) { _ in app.resume = nil } }.macSheet(520, 520, close: false)
                    }
                    .task(id: pendingImport?.count) { takeImport() }
            }
        }
        .foregroundStyle(Ink.text)
        .animation(app.unlocked ? .easeOut(duration: 0.18) : nil, value: app.status.state) // 锁定要立刻盖住，不能淡出
        #if os(iOS)
        .background { ToastWindow(app: app) }
        #else
        .overlay(alignment: .top) { ToastView() }
        #endif
        .onOpenURL { link = $0 }
        .onContinueUserActivity(ASCredentialExchangeActivity, perform: receive)
    }
    @ViewBuilder private var main: some View {
        #if os(iOS)
        if wide { SplitRoot() } else { PhoneRoot() }
        #else
        SplitRoot()
        #endif
    }
    private var wide: Bool {
        #if os(macOS)
        true
        #else
        width == .regular
        #endif
    }
    /// 系统把别的密码 App 导出的内容交过来。锁着的时候先收下，解锁后再写入
    private func receive(_ a: NSUserActivity) {
        guard let token = a.userInfo?[ASCredentialImportToken] as? UUID else { return app.show("没有收到导出的内容，请重新导出一次", bad: true) }
        Task {
            do {
                let list = Exchange.items(from: try await ASCredentialImportManager().importCredentials(token: token))
                guard !list.isEmpty else { return app.show("对方没有交来任何条目", bad: true) }
                pendingImport = list
                if !app.unlocked { app.show(app.status.state == "empty" ? "收到 \(list.count) 条，新建保险库后导入" : "收到 \(list.count) 条，解锁后导入") }
            } catch { app.show("接收失败，请重新导出一次。\(error.localizedDescription)", bad: true) }
        }
    }
    private func takeImport() {
        guard let list = pendingImport else { return }
        pendingImport = nil
        Task {
            do {
                let data = try JSONEncoder().encode(list)
                if let r = await app.importing("import", ["format": "items", "data": data.base64EncodedString()]) { app.show(r.text) }
            } catch { app.fail(error) }
        }
    }
}

struct ToastView: View {
    @EnvironmentObject var app: AppState
    var body: some View {
        if let t = app.toast {
            Text(t.text).font(.system(size: pt(15), weight: .semibold)).multilineTextAlignment(.center)
                .padding(.horizontal, 20).padding(.vertical, 13)
                .foregroundStyle(t.bad ? .white : Ink.bg)
                .background(t.bad ? Color(hex: 0xC62F2A) : Ink.text, in: .rect(cornerRadius: rd(22), style: .continuous))
                .padding(.horizontal, 24).padding(.top, 8)
                .transition(.move(edge: .top).combined(with: .opacity))
                .id(t.id)
                .onTapGesture { withAnimation(.quick) { app.toast = nil } }
                .accessibilityAddTraits(.isStaticText)
        }
    }
}

#if os(iOS)
/// 提示放在单独的窗口里，弹出的面板才不会把它盖住
private struct ToastWindow: UIViewRepresentable {
    var app: AppState
    final class Holder: UIView {
        var app: AppState?
        private var window2: UIWindow?
        private var cover: UIWindow?
        private var watching: [NSObjectProtocol] = []
        override func didMoveToWindow() {
            guard window2 == nil, let scene = window?.windowScene, let app else { return }
            let w = UIWindow(windowScene: scene)
            w.windowLevel = .alert + 1
            w.isUserInteractionEnabled = false
            w.backgroundColor = .clear
            let h = UIHostingController(rootView: ToastView().frame(maxHeight: .infinity, alignment: .top).environmentObject(app))
            h.view.backgroundColor = .clear
            w.rootViewController = h
            w.isHidden = false
            window2 = w
            // 系统会给多任务界面截图：失去活动状态时盖住一切，包括弹出的面板。
            // 只在当时已解锁才盖，所以面容验证过程中和通过之后都不会闪出它
            let c = UIWindow(windowScene: scene)
            c.windowLevel = .alert + 2
            c.rootViewController = UIHostingController(rootView: ZStack { Ink.bg; KeyLogo().foregroundStyle(Ink.text).frame(width: 40, height: 80) }.ignoresSafeArea())
            cover = c
            let n = NotificationCenter.default
            watching = [
                n.addObserver(forName: UIScene.willDeactivateNotification, object: scene, queue: .main) { [weak c, weak app] _ in MainActor.assumeIsolated { if app?.unlocked == true { c?.isHidden = false } } },
                n.addObserver(forName: UIScene.willEnterForegroundNotification, object: scene, queue: .main) { [weak c] _ in MainActor.assumeIsolated { c?.isHidden = true } },
                n.addObserver(forName: UIScene.didActivateNotification, object: scene, queue: .main) { [weak c] _ in MainActor.assumeIsolated { c?.isHidden = true } },
            ]
        }
    }
    func makeUIView(context: Context) -> Holder { let v = Holder(); v.app = app; return v }
    func updateUIView(_ v: Holder, context: Context) {}
}
#endif
