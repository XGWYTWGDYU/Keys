import CryptoKit
import Foundation
import LocalAuthentication

/// 保险库密钥的第二个封装：由本机 Secure Enclave 里的 ML-KEM-1024（后量子）私钥解开。
///
/// 不使用钥匙串。私钥永远留在 Secure Enclave，它给出的句柄只有这颗芯片认得，
/// 所以可以当普通文件存放。芯片坏了、系统重装或面容变更后这个文件就作废，
/// 此时用主密码（或恢复码）照样能打开保险库。
enum DeviceUnlock {
    private struct Envelope: Codable {
        var v = 2
        var enclaveKey: Data
        var encapsulated: Data
        var sealed: Data
    }
    private static var file: URL { KeysCore.directory.appending(path: "device.envelope") }

    static var enabled: Bool { load() != nil }
    private static func load() -> Envelope? {
        guard let d = try? Data(contentsOf: file), let e = try? JSONDecoder().decode(Envelope.self, from: d), e.v == 2 else { return nil }
        return e
    }

    static var available: Bool {
        SecureEnclave.isAvailable && LAContext().canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil)
    }
    static var name: String {
        let c = LAContext()
        _ = c.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil)
        switch c.biometryType {
        case .faceID: return "面容 ID"
        case .opticID: return "Optic ID"
        default: return "触控 ID"
        }
    }
    static var icon: String { name == "面容 ID" ? "faceid" : "touchid" }

    /// 封装只用公钥，因此不需要验证身份
    static func enable(vaultKey: Data) throws {
        var e: Unmanaged<CFError>?
        #if targetEnvironment(simulator)
        // 模拟器里的安全隔区不支持生物识别访问控制，只能靠 open() 里先验证面容；真机由芯片强制执行
        let flags: SecAccessControlCreateFlags = [.privateKeyUsage]
        #else
        let flags: SecAccessControlCreateFlags = [.privateKeyUsage, .biometryCurrentSet]
        #endif
        guard let access = SecAccessControlCreateWithFlags(nil, kSecAttrAccessibleWhenUnlockedThisDeviceOnly, flags, &e)
        else { throw e!.takeRetainedValue() as Error }
        let key = try SecureEnclave.MLKEM1024.PrivateKey(accessControl: access)
        let kem = try key.publicKey.encapsulate()
        let box = try AES.GCM.seal(vaultKey, using: kek(kem.sharedSecret, kem.encapsulated))
        let env = Envelope(enclaveKey: key.dataRepresentation, encapsulated: kem.encapsulated, sealed: box.combined!)
        try JSONEncoder().encode(env).write(to: file, options: .atomic)
        var f = file
        var v = URLResourceValues()
        v.isExcludedFromBackup = true // 换了设备就没用，不必进系统备份
        try? f.setResourceValues(v)
    }

    static func open(reason: String) async throws -> Data {
        guard let env = load() else { throw CocoaError(.fileReadCorruptFile) }
        let ctx = LAContext()
        ctx.localizedFallbackTitle = ""
        guard try await ctx.evaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, localizedReason: reason) else { throw LAError(.authenticationFailed) }
        // 已验证的 context 直接交给 Secure Enclave，只弹一次
        let key = try SecureEnclave.MLKEM1024.PrivateKey(dataRepresentation: env.enclaveKey, authenticationContext: ctx)
        let secret = try key.decapsulate(env.encapsulated)
        return try AES.GCM.open(.init(combined: env.sealed), using: kek(secret, env.encapsulated))
    }
    static func disable() { try? FileManager.default.removeItem(at: file) }

    /// AES-256 密钥，绑定到这一次封装的密文
    private static func kek(_ secret: SymmetricKey, _ encapsulated: Data) -> SymmetricKey {
        HKDF<SHA256>.deriveKey(inputKeyMaterial: secret, salt: Data("keys/device-envelope/2".utf8), info: Data(SHA256.hash(data: encapsulated)), outputByteCount: 32)
    }
}
