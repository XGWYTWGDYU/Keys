import ImageIO
import SwiftUI
import UniformTypeIdentifiers

/// 网站图标。直接向网站本身要，不经过任何第三方图标服务；加密后存在本机，不同步。
@MainActor
final class SiteIcons {
    static let shared = SiteIcons()
    private struct Entry { var image: Image?; var until: Date }
    private struct Stored: Decodable { var hosts: [String]; var at: UInt64?; var data: String? }
    private var memory: [String: Entry] = [:]
    private var running: [String: Task<Image?, Never>] = [:]
    private var epoch = 0

    func cached(_ url: String) -> Image? { memory[siteHost(url).lowercased()]?.image }

    func load(_ url: String) async -> Image? {
        let key = siteHost(url).lowercased()
        if let m = memory[key], m.until > .now { return m.image }
        if let t = running[key] { return await t.value }
        let now = epoch
        let t = Task { () -> Image? in
            let e = await find(url)
            if now == epoch { memory[key] = e; running[key] = nil }
            return now == epoch ? e.image : nil
        }
        running[key] = t
        return await t.value
    }
    /// 锁定时不留下看过哪些网站的痕迹
    func clear() {
        epoch += 1
        running.values.forEach { $0.cancel() }
        running = [:]; memory = [:]
    }

    private func find(_ url: String) async -> Entry {
        let core = KeysCore.shared
        guard let s: Stored = try? await core.call("icon_get", ["url": url]) else { return .init(image: nil, until: .now) }
        guard !s.hosts.isEmpty else { return .init(image: nil, until: .distantFuture) }
        let old = s.data.flatMap { Data(base64Encoded: $0) }.flatMap(Self.image)
        // 有图标的三个月后更新一次，没有的一周后再看看
        if let at = s.at, Date.now.timeIntervalSince(at.date) < (old == nil ? 7 : 90) * 86400 { return .init(image: old, until: .distantFuture) }
        let r = await IconFetcher.fetch(s.hosts)
        guard !Task.isCancelled else { return .init(image: old, until: .now) }
        // 没连上不算「没有」，过一会儿再试
        guard r.data != nil || r.answered else { return .init(image: old, until: .now + 600) }
        if r.data != nil || old == nil { try? await core.run("icon_put", ["url": url, "data": (r.data ?? Data()).base64EncodedString()]) }
        return .init(image: r.data.flatMap(Self.image) ?? old, until: .distantFuture)
    }
    private static func image(_ d: Data) -> Image? {
        guard let s = CGImageSourceCreateWithData(d as CFData, nil), let i = CGImageSourceCreateImageAtIndex(s, 0, nil) else { return nil }
        return Image(decorative: i, scale: 1)
    }
}

enum IconFetcher {
    static let side = 180
    private static let gate = Gate(4)
    private static let session: URLSession = {
        let c = URLSessionConfiguration.ephemeral
        c.httpShouldSetCookies = false
        c.httpCookieStorage = nil
        c.urlCredentialStorage = nil
        c.urlCache = nil
        c.timeoutIntervalForRequest = 8
        c.timeoutIntervalForResource = 20
        // 不少网站只给浏览器返回页面
        c.httpAdditionalHeaders = ["User-Agent": "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15", "Accept-Language": "en"]
        return URLSession(configuration: c)
    }()

    /// answered：网站有回应。用来区分「没有图标」和「没连上」
    static func fetch(_ hosts: [String]) async -> (data: Data?, answered: Bool) {
        await gate.enter()
        defer { Task { await gate.leave() } }
        var best: CGImage?, answered = false
        for h in hosts {
            guard !Task.isCancelled, let root = URL(string: "https://\(h)/") else { break }
            var from = root, urls: [URL] = []
            do {
                if let (d, u) = try await get(root, limit: 512 << 10) { from = u; urls = links(String(decoding: d, as: UTF8.self), u) }
                answered = true
            } catch { continue }
            urls += ["/apple-touch-icon.png", "/favicon.ico"].compactMap { URL(string: $0, relativeTo: from)?.absoluteURL }
            var seen = Set<URL>()
            for u in urls.filter({ $0.scheme == "https" && seen.insert($0).inserted }).prefix(6) {
                guard let (d, _) = try? await get(u, limit: 1 << 20), let i = decode(d) else { continue }
                if i.width > best?.width ?? 15 { best = i }
                if best?.width ?? 0 >= 120 { break }
            }
            if best?.width ?? 0 >= 48 { break }
        }
        return (best.flatMap(compose), answered)
    }
    private static func get(_ u: URL, limit: Int) async throws -> (Data, URL)? {
        let (bytes, r) = try await session.bytes(from: u)
        defer { bytes.task.cancel() }
        guard let h = r as? HTTPURLResponse, h.statusCode == 200, let final = h.url, final.scheme == "https" else { return nil }
        var d = Data()
        for try await b in bytes { d.append(b); if d.count >= limit { break } }
        return (d, final)
    }

    /// 页面里声明的图标，从最合适的尺寸排起
    static func links(_ html: String, _ base: URL) -> [URL] {
        func attr(_ tag: String, _ name: String) -> String {
            guard let r = try? NSRegularExpression(pattern: "\\s\(name)\\s*=\\s*(?:\"([^\"]*)\"|'([^']*)'|([^\\s>]+))", options: .caseInsensitive),
                  let m = r.firstMatch(in: tag, range: NSRange(tag.startIndex..., in: tag)) else { return "" }
            for i in 1...3 { if let x = Range(m.range(at: i), in: tag) { return String(tag[x]).replacingOccurrences(of: "&amp;", with: "&") } }
            return ""
        }
        guard let r = try? NSRegularExpression(pattern: "<link\\b[^>]*>", options: .caseInsensitive) else { return [] }
        let found: [(URL, Int)] = r.matches(in: html, range: NSRange(html.startIndex..., in: html)).compactMap { m in
            guard let x = Range(m.range, in: html) else { return nil }
            let tag = String(html[x]), rel = attr(tag, "rel").lowercased().split(separator: " "), href = attr(tag, "href")
            let touch = rel.contains { $0.hasPrefix("apple-touch-icon") }
            guard touch || rel.contains("icon"), !href.isEmpty, !attr(tag, "type").contains("svg"), !attr(tag, "media").contains("dark"),
                  let u = URL(string: href, relativeTo: base)?.absoluteURL, u.pathExtension.lowercased() != "svg" else { return nil }
            let size = attr(tag, "sizes").lowercased().split(whereSeparator: { " x".contains($0) }).compactMap { Int($0) }.max() ?? (touch ? 180 : 32)
            // 够大的里面挑最小的，不够大的里面挑最大的；苹果图标自带底色，优先
            return (u, (touch ? 10000 : 0) + (size >= 120 ? 5000 - min(size, 4000) : size))
        }
        return found.sorted { $0.1 > $1.1 }.map(\.0)
    }

    private static func decode(_ d: Data) -> CGImage? {
        guard let s = CGImageSourceCreateWithData(d as CFData, nil) else { return nil }
        // ico 里有好几个尺寸
        let width = { (i: Int) in (CGImageSourceCopyPropertiesAtIndex(s, i, nil) as? [CFString: Any])?[kCGImagePropertyPixelWidth] as? Int ?? 0 }
        guard let i = (0..<min(CGImageSourceGetCount(s), 32)).max(by: { width($0) < width($1) }), (16...4096).contains(width(i)) else { return nil }
        return CGImageSourceCreateThumbnailAtIndex(s, i, [kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceThumbnailMaxPixelSize: side] as CFDictionary)
    }
    /// 统一成方形：自带底色的铺满，透明或太小的垫上底色、留出边距
    private static func compose(_ i: CGImage) -> Data? {
        let n = side
        func canvas() -> CGContext? { CGContext(data: nil, width: n, height: n, bitsPerComponent: 8, bytesPerRow: n * 4, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) }
        guard let a = canvas(), let b = canvas() else { return nil }
        let k = CGFloat(n) / CGFloat(max(i.width, i.height)), w = CGFloat(i.width) * k, h = CGFloat(i.height) * k
        a.interpolationQuality = .high; b.interpolationQuality = .high
        a.draw(i, in: CGRect(x: (CGFloat(n) - w) / 2, y: (CGFloat(n) - h) / 2, width: w, height: h))
        guard let p = a.data?.assumingMemoryBound(to: UInt8.self), let full = a.makeImage() else { return nil }
        let corners = [(4, 4), (n - 5, 4), (4, n - 5), (n - 5, n - 5)].allSatisfy { p[($0.1 * n + $0.0) * 4 + 3] > 250 }
        var out = full
        if !corners || i.width < 64 {
            var light = 0, solid = 0
            for q in stride(from: 0, to: n * n * 4, by: 16) where p[q + 3] > 200 { solid += 1; if min(p[q], p[q + 1], p[q + 2]) > 225 { light += 1 } }
            let dark = !corners && solid > 0 && light * 10 > solid * 9 // 白色图案垫白底就看不见了
            b.setFillColor(red: dark ? 0.12 : 1, green: dark ? 0.12 : 1, blue: dark ? 0.13 : 1, alpha: 1)
            b.fill(CGRect(x: 0, y: 0, width: n, height: n))
            let m = CGFloat(n) * (i.width < 64 ? 0.24 : 0.15)
            b.draw(full, in: CGRect(x: m, y: m, width: CGFloat(n) - 2 * m, height: CGFloat(n) - 2 * m))
            guard let x = b.makeImage() else { return nil }
            out = x
        }
        let d = NSMutableData()
        guard let to = CGImageDestinationCreateWithData(d, UTType.png.identifier as CFString, 1, nil) else { return nil }
        CGImageDestinationAddImage(to, out, nil)
        return CGImageDestinationFinalize(to) ? d as Data : nil
    }
    private actor Gate {
        private var free: Int
        private var waiting: [CheckedContinuation<Void, Never>] = []
        init(_ n: Int) { free = n }
        func enter() async { if free > 0 { free -= 1 } else { await withCheckedContinuation { waiting.append($0) } } }
        func leave() { if waiting.isEmpty { free += 1 } else { waiting.removeFirst().resume() } }
    }
}
