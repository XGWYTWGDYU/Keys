import SwiftUI

/// 菜单栏快速访问
struct QuickAccess: View {
    @EnvironmentObject var app: AppState
    @State private var query = ""
    @State private var password = ""
    @State private var generating = false
    @FocusState private var focus: Bool
    private var list: [Summary] { app.visible.filter { query.isEmpty ? $0.favorite : $0.search.contains(query.lowercased()) } }
    var body: some View {
        VStack(spacing: 0) {
            if generating {
                HStack { Button { generating = false } label: { Label("返回", systemImage: "chevron.left").frame(height: ht(40)) }.buttonStyle(.plain); Spacer() }.padding(.horizontal, 16)
                GeneratorView()
            } else if app.unlocked {
                TextField("搜索", text: $query).textFieldStyle(.plain).font(.system(size: pt(17))).focused($focus).padding(.horizontal, 16).frame(height: ht(48)).block(15).padding(12)
                    .onSubmit { if let s = list.first { Task { await app.copyMain(s) } } }
                ScrollView {
                    LazyVStack(spacing: 2) {
                        ForEach(list) { s in
                            Button { Task { await app.copyMain(s) } } label: {
                                HStack(spacing: 12) {
                                    app.tile(s, 34)
                                    VStack(alignment: .leading) { Text(s.title).font(.system(size: pt(14), weight: .semibold)); Text(s.subtitle).font(.system(size: pt(12))).foregroundStyle(Ink.sub) }.lineLimit(1)
                                    Spacer(); Image(systemName: "square.on.square").foregroundStyle(Ink.sub)
                                }
                                .padding(.horizontal, 16).frame(height: ht(50)).contentShape(.rect)
                            }
                            .buttonStyle(PressStyle())
                        }
                    }
                }
                generatorButton
            } else {
                Spacer()
                KeyLogo().frame(width: 24, height: ht(48))
                SecretInput(prompt: "主密码", text: $password) { let p = password; password = ""; Task { _ = await app.unlock(password: p) } }.padding(20)
                if DeviceUnlock.enabled { Button("使用\(DeviceUnlock.name)") { Task { await app.unlockWithDevice() } }.buttonStyle(.plain) }
                Spacer()
                generatorButton // 生成密码不需要解锁
            }
        }
        .background(Ink.bg).foregroundStyle(Ink.text).onAppear { focus = true; app.inMenuBar = true }
            .onDisappear { app.inMenuBar = false; if !NSApp.isActive { app.leave() } }
    }
    private var generatorButton: some View {
        Button { generating = true } label: { Label("生成密码", systemImage: "dice") }.buttonStyle(BigButton(kind: .brass)).padding(12)
    }
}

/// 系统「服务」：在任何 App 的输入框里右键 → 服务，或按快捷键，直接插入一个新密码。
/// 解锁时会同时存进库里，锁定时复制到剪贴板以防丢失。
final class GeneratorService: NSObject {
    weak var app: AppState?
    init(_ a: AppState) { app = a }

    @MainActor @objc func generatePassword(_ pb: NSPasteboard, userData: String, error: AutoreleasingUnsafeMutablePointer<NSString>) {
        guard let s: Strength = try? KeysCore.shared.callSync("generate", ["recipe": ["length": 20]]), let p = s.password else {
            error.pointee = "无法生成密码"
            return
        }
        pb.clearContents()
        pb.setString(p, forType: .string)
        guard let app else { return }
        if app.unlocked {
            var i = Item()
            i.kind = "password"
            i.title = "生成的密码 \(Date.now.formatted(.dateTime.month().day().hour().minute()))"
            i.fields = [.init(id: "password", label: "密码", kind: "secret", value: p)]
            Task { await app.save(i) }
        } else {
            Platform.copy(p, seconds: 300)
        }
    }
}
