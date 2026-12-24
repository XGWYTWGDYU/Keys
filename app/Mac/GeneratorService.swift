import AppKit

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
