import Foundation
import KeysFFI

struct KeysError: LocalizedError, Decodable {
    let code: String
    let msg: String
    var errorDescription: String? { msg }
}

struct Nothing: Codable {}

/// Rust 核心的薄封装：JSON 进、JSON 出。
final class KeysCore: @unchecked Sendable {
    static let group = "group.app.jorh5c95ec"
    /// 与自动填充扩展共享的目录。macOS 上没有对应权限声明（本机签名）时返回 nil，改用 Application Support
    static let container: URL? = {
        #if os(macOS)
        guard let t = SecTaskCreateFromSelf(nil), let g = SecTaskCopyValueForEntitlement(t, "com.apple.security.application-groups" as CFString, nil) as? [String], g.contains(group) else { return nil }
        #endif
        return FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)
    }()
    static let directory: URL = {
        let fm = FileManager.default
        let base = container
            ?? fm.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let dir = base.appending(path: "Keys", directoryHint: .isDirectory)
        #if os(macOS) && !EXTENSION
        // 从本机签名版换到正式签名版：把原来的保险库搬进共享目录
        let old = fm.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appending(path: "Keys", directoryHint: .isDirectory)
        if container != nil, fm.fileExists(atPath: old.appending(path: "vault.db").path), !fm.fileExists(atPath: dir.path) { try? fm.moveItem(at: old, to: dir) }
        #endif
        try? fm.createDirectory(at: dir, withIntermediateDirectories: true)
        #if os(iOS)
        // 首次解锁手机后才可读，锁屏时后台同步仍能写入
        try? fm.setAttributes([.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication], ofItemAtPath: dir.path)
        #endif
        return dir
    }()
    static let shared = KeysCore()

    private let handle: OpaquePointer?
    private let queue = DispatchQueue(label: "keys.core", qos: .userInitiated)
    var onEvent: (([String: Any]) -> Void)?

    private init() {
        // 只属于这台机器的标记，不能随系统备份搬到别处
        var local = Self.directory.appending(path: "device", directoryHint: .isDirectory)
        try? FileManager.default.createDirectory(at: local, withIntermediateDirectories: true)
        var v = URLResourceValues()
        v.isExcludedFromBackup = true
        try? local.setResourceValues(v)
        handle = Self.directory.path.withCString { keys_open($0) }
        let _: Nothing? = try? callSync("host", ["id": HostIdentity.current(in: local)])
    }

    func callSync<T: Decodable>(_ op: String, _ args: [String: Any?] = [:], as: T.Type = T.self) throws -> T {
        guard let handle else { throw KeysError(code: "open", msg: "无法打开保险库文件") }
        var req = args.compactMapValues { $0 }
        req["op"] = op
        let json = try JSONSerialization.data(withJSONObject: req)
        let raw = String(decoding: json, as: UTF8.self).withCString { keys_call(handle, $0) }
        guard let raw else { throw KeysError(code: "ffi", msg: "内部错误") }
        defer { keys_free(raw) }
        let r = try JSONDecoder().decode(Reply<T>.self, from: Data(bytesNoCopy: raw, count: strlen(raw), deallocator: .none))
        if let e = r.error { throw e }
        guard let ok = r.ok else { throw KeysError(code: "ffi", msg: "内部错误") }
        return ok
    }

    func call<T: Decodable>(_ op: String, _ args: [String: Any?] = [:], as: T.Type = T.self) async throws -> T {
        try await withCheckedThrowingContinuation { c in
            queue.async { c.resume(with: Result { try self.callSync(op, args, as: T.self) }) }
        }
    }
    /// 要联网的操作：核心不会占着锁，这里也不排进串行队列，以免卡住别的请求
    func runApart(_ op: String, _ args: [String: Any?] = [:]) async throws {
        let _: Nothing = try await withCheckedThrowingContinuation { c in
            DispatchQueue.global(qos: .utility).async { c.resume(with: Result { try self.callSync(op, args) }) }
        }
    }
    func run(_ op: String, _ args: [String: Any?] = [:]) async throws {
        let _: Nothing = try await call(op, args)
    }

    /// 等排在前面的操作都做完
    func settle() async { await withCheckedContinuation { c in queue.async { c.resume() } } }

    func listen() {
        keys_on_event(handle, { ctx, json in
            guard let ctx, let json else { return }
            let me = Unmanaged<KeysCore>.fromOpaque(ctx).takeUnretainedValue()
            let data = Data(bytes: json, count: strlen(json))
            guard let v = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { return }
            DispatchQueue.main.async { me.onEvent?(v) }
        }, Unmanaged.passUnretained(self).toOpaque())
    }

    private struct Reply<T: Decodable>: Decodable {
        let ok: T?
        let error: KeysError?
    }
}

extension Encodable {
    /// 传给核心的参数需要是 JSON 对象
    var json: Any {
        (try? JSONSerialization.jsonObject(with: JSONEncoder().encode(self), options: .fragmentsAllowed)) ?? NSNull()
    }
}
extension Data {
    init?(b64url s: String) {
        var t = s.replacingOccurrences(of: "-", with: "+").replacingOccurrences(of: "_", with: "/")
        t += String(repeating: "=", count: (4 - t.count % 4) % 4)
        self.init(base64Encoded: t)
    }
    var b64url: String {
        base64EncodedString().replacingOccurrences(of: "+", with: "-").replacingOccurrences(of: "/", with: "_").replacingOccurrences(of: "=", with: "")
    }
}
