import SwiftUI
import UniformTypeIdentifiers

extension UTType {
    static let keysBackup = UTType(exportedAs: "app.jorh5c95ec.backup")
    static let keysExport = UTType(exportedAs: "app.jorh5c95ec.export")
}

// MARK: 首次使用

struct OnboardingView: View {
    @Binding var link: URL?
    @State private var path: [Step] = []
    enum Step: Hashable { case create, join(String), restore }

    var body: some View {
        NavigationStack(path: $path) {
            VStack(spacing: 0) {
                Spacer()
                AppMark()
                Text("Keys").font(.system(size: pt(28), weight: .semibold)).padding(.top, isMac ? 16 : 26)
                if isMac { Spacer().frame(height: 32) } else { Spacer() }
                VStack(spacing: 10) {
                    Button("新建保险库") { path = [.create] }.buttonStyle(BigButton())
                    Button("从另一台设备加入") { path = [.join("")] }.buttonStyle(BigButton(kind: .quiet))
                    Button("从备份恢复") { path = [.restore] }.buttonStyle(BigButton(kind: .quiet))
                }
                if isMac { Spacer() }
            }
            .padding(.horizontal, 24).padding(.bottom, 8).frame(maxWidth: isMac ? 328 : 480)
            .frame(maxWidth: .infinity, maxHeight: .infinity).background(Ink.bg)
            .navigationDestination(for: Step.self) {
                switch $0 {
                case .create: CreateView()
                case .join(let c): JoinView(code: c)
                case .restore: RestoreView()
                }
            }
        }
        .onChange(of: link, initial: true) { _, u in
            if let c = u.flatMap(pairCode) { path = [.join(c)]; link = nil }
        }
    }
}
struct AppMark: View {
    var body: some View {
        KeyLogo().foregroundStyle(Ink.onBrass).frame(width: isMac ? 22 : 30, height: isMac ? 44 : 60).frame(width: isMac ? 80 : 108, height: isMac ? 80 : 108)
            .background(Ink.brass, in: .rect(cornerRadius: isMac ? 22 : 32, style: .continuous))
    }
}
func pairCode(_ u: URL) -> String? {
    guard u.scheme == "keys", u.host() == "pair" else { return nil }
    return URLComponents(url: u, resolvingAgainstBaseURL: false)?.queryItems?.first { $0.name == "code" }?.value
}

struct FormPage<C: View>: View {
    var title: String, text = ""
    @ViewBuilder var content: C
    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                Text(title).font(.system(size: pt(32), weight: .semibold)).tracking(-0.5).accessibilityAddTraits(.isHeader)
                if !text.isEmpty { Text(text).font(.system(size: pt(16))).foregroundStyle(Ink.sub).fixedSize(horizontal: false, vertical: true) }
                Spacer().frame(height: 4)
                content
            }
            .padding(24).frame(maxWidth: isMac ? 408 : 480).frame(maxWidth: .infinity)
        }
        .defaultScrollAnchor(isMac ? .center : .top, for: .alignment)
        .scrollDismissesKeyboard(.interactively)
        .background(Ink.bg).foregroundStyle(Ink.text)
    }
}

struct NewPassword: View {
    @Binding var a: String
    @Binding var b: String
    @State private var strength: Strength?
    static func valid(_ a: String, _ b: String) -> Bool { a.count >= 8 && a == b }
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            SecretInput(prompt: "主密码（至少 8 位）", text: $a, auto: true)
            StrengthBar(score: strength?.score ?? 0).padding(.horizontal, 6).opacity(a.isEmpty ? 0 : 1)
            SecretInput(prompt: "再输入一次", text: $b)
            if !b.isEmpty, a != b { Text("两次输入不一致").font(.footnote).foregroundStyle(Ink.bad).padding(.horizontal, 6) }
        }
        .task(id: a) { strength = try? await KeysCore.shared.call("strength", ["password": a]) }
    }
}

struct CreateView: View {
    @EnvironmentObject var app: AppState
    @State private var a = ""
    @State private var b = ""
    var body: some View {
        FormPage(title: "设置主密码", text: "忘记后无法找回。") {
            NewPassword(a: $a, b: $b)
            Button(app.busy ? "正在创建…" : "创建") { Task { await app.create(password: a) } }
                .buttonStyle(BigButton()).disabled(!NewPassword.valid(a, b) || app.busy).padding(.top, 8)
        }
    }
}

struct JoinView: View {
    @EnvironmentObject var app: AppState
    @EnvironmentObject var sync: SyncEngine
    @State var code: String
    /// 已有保险库的设备重新登记时，从设备页以弹窗打开
    var done: (() -> Void)?
    @State private var working = false
    @State private var scanning = false
    var body: some View {
        FormPage(title: "输入配对码", text: "在另一台设备的「我的 → 设备 → 添加设备」里查看，两台要在同一网络。") {
            TextField("0000-0000-0000", text: $code)
                .font(.system(size: pt(27), weight: .semibold, design: .monospaced)).minimumScaleFactor(0.7).multilineTextAlignment(.center).textFieldStyle(.plain)
                .asciiCaps().plainInput().frame(minHeight: ht(84)).block(22)
                .onChange(of: code) { if clean.count == 12 { go() } }
            Button(working ? "正在寻找设备…" : "加入") { go() }.buttonStyle(BigButton()).disabled(clean.count != 12 || working)
            #if os(iOS)
            Button { scanning = true } label: { Label("扫描二维码", systemImage: "qrcode.viewfinder") }.buttonStyle(BigButton(kind: .quiet)).disabled(working)
                .sheet(isPresented: $scanning) {
                    ScannerSheet { s in
                        guard let u = URL(string: s), let c = pairCode(u) else { return false }
                        code = c; scanning = false; return true
                    }
                }
            #endif
        }
    }
    /// 输入时不改写文本框，否则快速输入或使用输入法时会丢字
    private var clean: String { String(code.uppercased().filter { $0.isASCII && ($0.isLetter || $0.isNumber) }.prefix(12)) }
    private func go() {
        guard !working else { return }
        working = true
        let code = clean
        Task {
            do { try await sync.join(code: code); await app.joined(); done?() } catch { app.fail(error); if done != nil { sync.start() } }
            working = false
        }
    }
}

struct RestoreView: View {
    @EnvironmentObject var app: AppState
    @State private var picking = false
    @State private var data: Data?
    @State private var info: BackupInfo?
    @State private var secret = ""
    @State private var recovery = false
    var body: some View {
        FormPage(title: "从备份恢复", text: "用备份当时的主密码或恢复码打开。") {
            Button { picking = true } label: {
                HStack(spacing: 14) {
                    Image(systemName: info == nil ? "doc.badge.plus" : "checkmark.circle.fill").font(.system(size: pt(22)))
                    VStack(alignment: .leading, spacing: 2) {
                        Text(info == nil ? "选择备份文件" : "\(info!.items) 个条目").font(.system(size: pt(17), weight: .semibold))
                        if let i = info { Text("\(i.device) · \(i.created.date.formatted(date: .abbreviated, time: .shortened))").font(.footnote).foregroundStyle(Ink.sub) }
                    }
                    Spacer()
                }
                .padding(18).block()
            }
            .buttonStyle(PressStyle())
            .fileImporter(isPresented: $picking, allowedContentTypes: [.keysBackup, .data]) { r in
                guard case .success(let u) = r else { return }
                Task {
                    guard let d = readFile(u) else { return app.show("无法读取这个文件", bad: true) }
                    do { info = try await app.core.call("backup_inspect", ["data": d.base64EncodedString()]); data = d } catch { app.fail(error) }
                }
            }
            if let info, let data {
                if recovery { Input(prompt: "恢复码", text: $secret) } else { SecretInput(prompt: "备份时的主密码", text: $secret) }
                if info.recovery {
                    Button(recovery ? "改用主密码" : "改用恢复码") { recovery.toggle(); secret = "" }.font(.subheadline.weight(.semibold)).buttonStyle(.plain).padding(.horizontal, 6)
                }
                Button(app.busy ? "正在恢复…" : "恢复") { Task { _ = await app.restore(data, secret: secret, recovery: recovery) } }
                    .buttonStyle(BigButton()).disabled(secret.isEmpty || app.busy)
            }
        }
    }
}
func readFile(_ u: URL) -> Data? {
    let ok = u.startAccessingSecurityScopedResource()
    defer { if ok { u.stopAccessingSecurityScopedResource() } }
    return try? Data(contentsOf: u)
}

struct BiometricOffer: View {
    @EnvironmentObject var app: AppState
    var body: some View {
        VStack(spacing: 14) {
            Spacer()
            Image(systemName: DeviceUnlock.icon).font(.system(size: pt(60), weight: .light))
            Text("用\(DeviceUnlock.name)解锁").font(.system(size: pt(26), weight: .semibold)).padding(.top, 10)
            Text("主密码仍然可用。").font(.system(size: pt(16))).foregroundStyle(Ink.sub).multilineTextAlignment(.center)
            Spacer()
            Button("开启") { Task { if await app.enableDeviceUnlock(password: nil) { app.offerBiometrics = false } } }.buttonStyle(BigButton())
            Button("以后再说") { app.offerBiometrics = false }.font(.system(size: pt(16), weight: .semibold)).buttonStyle(.plain).frame(minHeight: ht(44))
        }
        .padding(24).presentationDetents([.height(380)]).presentationBackground(Ink.bg).foregroundStyle(Ink.text).macSheet(340, 320, close: false)
    }
}

// MARK: 解锁

struct UnlockView: View {
    @EnvironmentObject var app: AppState
    @State private var password = ""
    @State private var wrong = 0
    @State private var recovering = false
    @State private var erasing = false
    var body: some View {
        VStack(spacing: 0) {
            Spacer()
            AppMark()
                .rotationEffect(.degrees(app.busy ? 90 : 0)).animation(.spring(duration: 0.6, bounce: 0.3), value: app.busy)
            Text("已锁定").font(.system(size: pt(28), weight: .semibold)).padding(.top, isMac ? 16 : 26)
            if isMac { Spacer().frame(height: 32) } else { Spacer() }
            VStack(spacing: 12) {
                SecretInput(prompt: "主密码", text: $password, submit: go).keyframeAnimator(initialValue: 0.0, trigger: wrong) { v, x in v.offset(x: x) } keyframes: { _ in
                    KeyframeTrack { LinearKeyframe(10, duration: 0.06); LinearKeyframe(-8, duration: 0.08); LinearKeyframe(5, duration: 0.08); LinearKeyframe(0, duration: 0.08) }
                }
                Button(app.busy ? "正在解锁…" : "解锁", action: go).buttonStyle(BigButton()).disabled(password.isEmpty || app.busy)
                if DeviceUnlock.enabled {
                    Button { Task { await app.unlockWithDevice() } } label: { Label("使用\(DeviceUnlock.name)", systemImage: DeviceUnlock.icon) }.buttonStyle(BigButton(kind: .quiet))
                }
                // 平时不占地方；输错了才给出别的出路
                HStack(spacing: 24) {
                    if wrong > 0, app.status.recovery == true { Button("使用恢复码") { recovering = true } }
                    if wrong > 2 { Button("移除本机保险库…") { erasing = true } }
                }
                .font(.system(size: pt(15), weight: .medium)).foregroundStyle(Ink.sub).buttonStyle(.plain).frame(height: wrong > 0 && app.status.recovery == true || wrong > 2 ? ht(44) : 0)
            }
            if isMac { Spacer() }
        }
        .padding(.horizontal, 24).padding(.bottom, 8).frame(maxWidth: isMac ? 328 : 440)
        .task { await app.askIfNeeded() }
        .sheet(isPresented: $recovering) { RecoverSheet().macSheet(420, 440) }
        .confirmationDialog("移除本机保险库？", isPresented: $erasing, titleVisibility: .visible) {
            Button("移除", role: .destructive) { Task { await app.erase() } }
        } message: { Text("这台设备上的数据会被永久删除。其他设备和备份文件不受影响；如果两者都没有，内容将无法找回。") }
    }
    private func go() {
        guard !password.isEmpty, !app.busy else { return }
        let p = password
        Task { if await app.unlock(password: p) { password = "" } else { wrong += 1 } }
    }
}

struct RecoverSheet: View {
    @EnvironmentObject var app: AppState
    @Environment(\.dismiss) private var dismiss
    @State private var code = ""
    @State private var a = ""
    @State private var b = ""
    var body: some View {
        FormPage(title: "使用恢复码", text: "恢复后需要设置新的主密码。") {
            Input(prompt: "恢复码", text: $code)
            NewPassword(a: $a, b: $b)
            Button("恢复并设置") { Task { if await app.recover(code: code, password: a) { dismiss() } } }
                .buttonStyle(BigButton()).disabled(code.isEmpty || !NewPassword.valid(a, b) || app.busy)
        }
    }
}
