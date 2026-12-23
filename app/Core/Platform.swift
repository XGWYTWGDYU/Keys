import SwiftUI
#if os(iOS)
import UIKit
#else
import AppKit
#endif

enum Platform {
    #if os(iOS)
    static let name = UIDevice.current.userInterfaceIdiom == .pad ? "ipad" : "ios"
    static var deviceName: String { UIDevice.current.name }
    #else
    static let name = "mac"
    static var deviceName: String { Host.current().localizedName ?? "Mac" }
    #endif

    #if !EXTENSION
    @MainActor static var isActive: Bool {
        #if os(iOS)
        UIApplication.shared.applicationState == .active
        #else
        NSApp.isActive
        #endif
    }
    #endif

    /// 复制敏感内容：不经通用剪贴板传到别的设备，到时自动清除
    static func copy(_ s: String, seconds: Int) {
        #if os(iOS)
        var o: [UIPasteboard.OptionsKey: Any] = [.localOnly: true]
        if seconds > 0 { o[.expirationDate] = Date.now.addingTimeInterval(Double(seconds)) }
        UIPasteboard.general.setItems([["public.utf8-plain-text": s]], options: o)
        #else
        let p = NSPasteboard.general
        p.prepareForNewContents(with: .currentHostOnly)
        p.setString(s, forType: .string)
        p.setString("", forType: .init("org.nspasteboard.ConcealedType"))
        let n = p.changeCount
        if seconds > 0 {
            DispatchQueue.main.asyncAfter(deadline: .now() + Double(seconds)) { if p.changeCount == n { p.clearContents() } }
        }
        #endif
    }
    /// 退到后台后再多要一点时间，把手头的事做完
    @MainActor static func inBackground(expired: @escaping @MainActor () -> Void = {}, _ work: @escaping @MainActor () async -> Void) {
        #if os(iOS) && !EXTENSION
        var id = UIBackgroundTaskIdentifier.invalid
        id = UIApplication.shared.beginBackgroundTask { MainActor.assumeIsolated { expired() }; UIApplication.shared.endBackgroundTask(id); id = .invalid }
        Task { await work(); if id != .invalid { UIApplication.shared.endBackgroundTask(id) } }
        #else
        Task { await work() }
        #endif
    }
    static func haptic() {
        #if os(iOS)
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        #endif
    }
}
