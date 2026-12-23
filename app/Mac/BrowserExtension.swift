import AppKit
import SwiftUI

/// 浏览器扩展由 Keys 托管：扩展随 App 分发，启动时放到一个固定位置，浏览器从那里加载。
/// Keys 升级后那份文件随之更新，扩展发现版本变了会自己重新加载。
enum BrowserExtension {
    struct Browser: Identifiable, Hashable { var name: String, bundle: String, dir: String; var id: String { bundle } }
    static let id = "aihigbncdaohkbfchgocbemgbdfkkfag"
    private static let host = "app.jorh5c95ec.bridge"
    static let known = [
        Browser(name: "Chrome", bundle: "com.google.Chrome", dir: "Google/Chrome"),
        Browser(name: "Chrome Beta", bundle: "com.google.Chrome.beta", dir: "Google/Chrome Beta"),
        Browser(name: "Edge", bundle: "com.microsoft.edgemac", dir: "Microsoft Edge"),
        Browser(name: "Brave", bundle: "com.brave.Browser", dir: "BraveSoftware/Brave-Browser"),
        Browser(name: "Arc", bundle: "company.thebrowser.Browser", dir: "Arc/User Data"),
        Browser(name: "Chromium", bundle: "org.chromium.Chromium", dir: "Chromium"),
    ]
    static var installed: [Browser] { known.filter { NSWorkspace.shared.urlForApplication(withBundleIdentifier: $0.bundle) != nil } }

    private static var support: URL { FileManager.default.homeDirectoryForCurrentUser.appending(path: "Library/Application Support") }
    /// 不放在保险库目录里：那个目录会随签名方式搬家，而浏览器记住的是路径
    static var folder: URL { support.appending(path: "app.jorh5c95ec/Keys Extension", directoryHint: .isDirectory) }

    /// 每次启动调用：补齐或更新托管的扩展，并让已登记的浏览器指向当前这份 App
    static func refresh() throws {
        let fm = FileManager.default
        guard let source = Bundle.main.url(forResource: "extension", withExtension: nil) else { throw CocoaError(.fileNoSuchFile) }
        if !fm.contentsEqual(atPath: source.path, andPath: folder.path) {
            let parent = folder.deletingLastPathComponent(), fresh = parent.appending(path: ".new")
            try fm.createDirectory(at: parent, withIntermediateDirectories: true)
            try? fm.removeItem(at: fresh)
            try fm.copyItem(at: source, to: fresh)
            // 整个目录一次换掉，浏览器不会读到一半新一半旧
            if fm.fileExists(atPath: folder.path) { _ = try fm.replaceItemAt(folder, withItemAt: fresh) } else { try fm.moveItem(at: fresh, to: folder) }
        }
        for b in known where registered(b) { try register(b) }
    }

    private static func manifest(_ b: Browser) -> URL { support.appending(path: "\(b.dir)/NativeMessagingHosts/\(host).json") }
    static func registered(_ b: Browser) -> Bool { FileManager.default.fileExists(atPath: manifest(b).path) }
    /// 告诉浏览器：只有这个扩展可以启动 keys-bridge
    static func register(_ b: Browser) throws {
        let body: [String: Any] = ["name": host, "description": "Keys", "path": Bundle.main.bundleURL.appending(path: "Contents/Helpers/keys-bridge").path, "type": "stdio", "allowed_origins": ["chrome-extension://\(id)/"]]
        let data = try JSONSerialization.data(withJSONObject: body, options: [.prettyPrinted, .withoutEscapingSlashes, .sortedKeys])
        let file = manifest(b)
        guard (try? Data(contentsOf: file)) != data else { return }
        try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try data.write(to: file, options: .atomic)
    }
    static func openPage(_ b: Browser) {
        guard let app = NSWorkspace.shared.urlForApplication(withBundleIdentifier: b.bundle) else { return }
        NSWorkspace.shared.open([URL(string: "chrome://extensions")!], withApplicationAt: app, configuration: NSWorkspace.OpenConfiguration(), completionHandler: nil)
    }
}

struct BrowserSettings: View {
    struct Bridge: Codable, Identifiable { var id: String, name: String, at: UInt64 }
    @EnvironmentObject var app: AppState
    @EnvironmentObject var mac: MacServices
    @State private var bridges: [Bridge] = []
    @State private var loaded = false
    @State private var adding: BrowserExtension.Browser?
    var body: some View {
        Page(title: "浏览器与 SSH") {
            let found = BrowserExtension.installed
            if found.isEmpty { Note("没有找到支持的浏览器。") }
            VStack(spacing: 0) {
                ForEach(found) { b in
                    HStack {
                        Text(b.name).font(.system(size: pt(17), weight: .semibold))
                        Spacer()
                        Button(BrowserExtension.registered(b) ? "重新添加" : "添加扩展") { add(b) }.buttonStyle(.plain).fontWeight(.semibold)
                    }
                    .padding(.horizontal, 18).frame(minHeight: ht(56))
                }
            }
            .block()
            if let b = adding { steps(b) }
            if !bridges.isEmpty {
                SectionTitle("已连接")
                VStack(spacing: 0) {
                    ForEach(bridges) { b in
                        HStack {
                            Text(b.name).font(.system(size: pt(17), weight: .semibold)); Spacer()
                            Button("断开") { Task { try? await app.core.run("bridge_revoke", ["id": b.id]); await load() } }.foregroundStyle(Ink.bad).buttonStyle(.plain)
                        }
                        .padding(.horizontal, 18).frame(minHeight: ht(56))
                    }
                }
                .block()
            }
            SectionTitle("SSH")
            Text("Host *\n  IdentityAgent \"\(MacServices.agentPath)\"").font(.system(size: pt(13), design: .monospaced)).textSelection(.enabled).frame(maxWidth: .infinity, alignment: .leading).padding(18).block()
            Note("加进 ~/.ssh/config。每次使用密钥都会要你确认。")
        }
        .task { await load() }
        .onDisappear { app.holdUntil = nil }
        .onChange(of: mac.prompt) { Task { await load() } }
    }

    private func steps(_ b: BrowserExtension.Browser) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            step(1, "在 \(b.name) 的 chrome://extensions 页面打开右上角的“开发者模式”，之后别关")
            step(2, "把这个图标拖进那个页面")
            HStack(spacing: 14) {
                KeyLogo().foregroundStyle(Ink.onBrass).frame(width: 14, height: 28).frame(width: 56, height: 56).background(Ink.brass, in: .rect(cornerRadius: 16, style: .continuous))
                    .onDrag { NSItemProvider(object: BrowserExtension.folder as NSURL) }
                    .accessibilityLabel("Keys 扩展，可拖动")
                Button("在访达中显示") { NSWorkspace.shared.activateFileViewerSelecting([BrowserExtension.folder]) }.buttonStyle(.plain).foregroundStyle(Ink.sub)
                Button("打开扩展页面") { BrowserExtension.openPage(b) }.buttonStyle(.plain).foregroundStyle(Ink.sub)
            }
            .padding(.leading, 30)
            step(3, "点工具栏里的 Keys，输入这里显示的 6 位码")
        }
        .frame(maxWidth: .infinity, alignment: .leading).padding(18).block()
    }
    private func step(_ n: Int, _ t: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Text("\(n)").font(.system(size: pt(15), weight: .semibold, design: .monospaced)).frame(width: 18, alignment: .leading)
            Text(t).font(.system(size: pt(15)))
        }
    }
    private func add(_ b: BrowserExtension.Browser) {
        do {
            try BrowserExtension.refresh()
            try BrowserExtension.register(b)
            adding = b
            app.holdUntil = .now + 300
            BrowserExtension.openPage(b)
        } catch { app.fail(error) }
    }
    private func load() async {
        let now: [Bridge] = (try? await app.core.call("bridges")) ?? []
        if loaded, now.count > bridges.count { adding = nil; app.holdUntil = nil } // 连上了，步骤就不用再显示
        bridges = now
        loaded = true
    }
}
