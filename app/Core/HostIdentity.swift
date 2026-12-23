import CryptoKit
import Foundation
#if os(iOS)
import UIKit
#else
import IOKit
#endif

/// 「这是哪台机器」的标记。换机或整机还原把保险库原样搬走时，核心靠它发现，
/// 并换一个新的设备身份，否则两台设备的修订序号会相撞，同步就会丢东西。
enum HostIdentity {
    #if os(macOS)
    static func current(in _: URL) -> String {
        let s = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("IOPlatformExpertDevice"))
        defer { IOObjectRelease(s) }
        let id = IORegistryEntryCreateCFProperty(s, kIOPlatformUUIDKey as CFString, kCFAllocatorDefault, 0)?.takeRetainedValue() as? String
        return id.map { SHA256.hash(data: Data("keys/host/\($0)".utf8)).map { String(format: "%02x", $0) }.joined() } ?? ""
    }
    #else
    /// 厂商标识重装 App 时也可能变，所以只当快速判断；变了再问安全隔区，它的私钥搬不走
    private struct Saved: Codable { var token: String, vendor: String, key: Data, sealed: Data }

    static func current(in dir: URL) -> String {
        let file = dir.appending(path: "host")
        let vendor = UIDevice.current.identifierForVendor?.uuidString ?? ""
        do {
            var s = try JSONDecoder().decode(Saved.self, from: Data(contentsOf: file))
            if s.vendor == vendor { return s.token }
            // 暂时拿不到厂商标识时不下结论
            if vendor.isEmpty { return "" }
            if let k = try? SecureEnclave.MLKEM1024.PrivateKey(dataRepresentation: s.key), let secret = try? k.decapsulate(s.sealed), hex(secret) == s.token {
                s.vendor = vendor
                try? JSONEncoder().encode(s).write(to: file, options: .atomic)
                return s.token
            }
        } catch CocoaError.fileReadNoSuchFile {} catch is DecodingError {} catch { return "" }
        guard !vendor.isEmpty, let k = try? SecureEnclave.MLKEM1024.PrivateKey(), let kem = try? k.publicKey.encapsulate() else { return "" }
        let s = Saved(token: hex(kem.sharedSecret), vendor: vendor, key: k.dataRepresentation, sealed: kem.encapsulated)
        guard (try? JSONEncoder().encode(s).write(to: file, options: .atomic)) != nil else { return "" }
        return s.token
    }
    private static func hex(_ k: SymmetricKey) -> String {
        k.withUnsafeBytes { SHA256.hash(data: Data($0)) }.map { String(format: "%02x", $0) }.joined()
    }
    #endif
}
