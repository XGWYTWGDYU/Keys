import Foundation
import Network

/// 只负责搬运字节：发现、连接、收发。所有密码学与合并逻辑都在 Rust 里。
@MainActor
final class SyncEngine: ObservableObject {
    enum Phase: Equatable { case idle, syncing, done(Date), failed(String) }
    @Published var phase: Phase = .idle
    @Published var nearby = 0
    @Published var offer: PairOffer?
    @Published var justPaired: String?

    var onReceived: () -> Void = {}

    private static let type = "_keys-sync._tcp"
    private let core = KeysCore.shared
    private let instance = UUID().uuidString
    private var listener: NWListener?
    private var browser: NWBrowser?
    /// 搜索被系统挡住的原因，例如没有本地网络权限
    private var blocked: String?
    private var peers: [NWEndpoint] = []
    private var links: [ObjectIdentifier: Link] = [:]
    private var debounce: Task<Void, Never>?
    private var ticker: Task<Void, Never>?
    private var joining: (code: String, done: (Result<Void, Error>) -> Void)?

    private static var params: NWParameters {
        let tcp = NWProtocolTCP.Options()
        tcp.enableKeepalive = true
        tcp.connectionTimeout = 8
        let p = NWParameters(tls: nil, tcp: tcp) // 加密由 Noise 完成
        p.includePeerToPeer = true               // 没有路由器时设备间直连
        return p
    }

    // MARK: 日常同步

    func start() {
        guard listener == nil else { return }
        Task { await listen(); browse() }
        ticker = Task { [weak self] in
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(60))
                self?.syncAll()
            }
        }
    }
    func stop() {
        listener?.cancel(); listener = nil
        browser?.cancel(); browser = nil
        ticker?.cancel(); debounce?.cancel()
        links.values.forEach { $0.close() }
        links = [:]; peers = []; nearby = 0; offer = nil; phase = .idle
    }
    private var pending = false
    /// 离开前把刚改的内容送出去，最多等几秒；没送完的下次再补
    func flush() async {
        guard pending || !links.isEmpty else { return }
        debounce?.cancel()
        if pending { syncAll() }
        for _ in 0..<40 where !links.isEmpty { try? await Task.sleep(for: .milliseconds(100)) }
    }
    func changed() {
        pending = true
        debounce?.cancel()
        debounce = Task { [weak self] in
            try? await Task.sleep(for: .seconds(1))
            guard !Task.isCancelled else { return }
            self?.syncAll()
        }
    }
    func syncAll() {
        pending = false
        for p in peers { dial(p) }
    }

    private struct Beacon: Decodable { let n: String, t: String }

    private func service() async -> NWListener.Service? {
        guard let b: Beacon = try? await core.call("beacon") else { return nil }
        var txt = NWTXTRecord(["n": b.n, "t": b.t])
        if offer != nil { txt["p"] = "1" }
        return .init(name: instance, type: Self.type, txtRecord: txt)
    }
    private func listen() async {
        guard let s = await service(), let l = try? NWListener(using: Self.params) else { return }
        l.service = s
        l.newConnectionHandler = { [weak self] c in Task { @MainActor in await self?.accept(c) } }
        l.stateUpdateHandler = { [weak self] st in
            Task { @MainActor in
                guard let self, self.listener === l else { return }
                switch st {
                case .waiting(let e): if let m = Self.explain(e) { self.phase = .failed(m) }
                case .ready: if case .failed = self.phase { self.phase = .idle }
                case .failed(let e):
                    if let m = Self.explain(e) { self.phase = .failed(m) }
                    self.listener = nil
                    // 用户还没点「允许」，或从后台回来时系统已收回连接：稍后重来，不必重启 App
                    try? await Task.sleep(for: .seconds(5))
                    if self.ticker?.isCancelled == false, self.listener == nil { await self.listen() }
                default: break
                }
            }
        }
        listener = l
        l.start(queue: .main)
    }
    /// 只有用户能处理的才说；其余是暂时的，会自动重试，原始报错对用户没有意义
    static func explain(_ e: NWError) -> String? {
        if case .dns(let c) = e, c == -65570 || c == -65555 { return "没有本地网络权限，请在系统设置的「隐私与安全性 → 本地网络」里打开 Keys" }
        return nil
    }
    private func browse() {
        let b = NWBrowser(for: .bonjourWithTXTRecord(type: Self.type, domain: nil), using: Self.params)
        b.browseResultsChangedHandler = { [weak self] results, _ in Task { @MainActor in await self?.found(results) } }
        b.stateUpdateHandler = { [weak self, weak b] st in
            Task { @MainActor in
                guard let self, let b, self.browser === b else { return }
                switch st {
                case .waiting(let e): self.blocked = Self.explain(e)
                case .ready: self.blocked = nil
                case .failed(let e):
                    self.blocked = Self.explain(e)
                    try? await Task.sleep(for: .seconds(3))
                    if self.browser === b { self.browse() }
                default: break
                }
            }
        }
        browser = b
        b.start(queue: .main)
    }
    private func found(_ results: Set<NWBrowser.Result>) async {
        if let j = joining {
            for r in results {
                if case .bonjour(let txt) = r.metadata, txt["p"] == "1" { joining = nil; join(r.endpoint, j); return }
            }
            return
        }
        var ok: [NWEndpoint] = []
        for r in results {
            guard case .service(let name, _, _, _) = r.endpoint, name != instance, case .bonjour(let txt) = r.metadata,
                  let n = txt["n"], let t = txt["t"],
                  (try? await core.call("beacon_check", ["n": n, "t": t], as: Bool.self)) == true else { continue }
            ok.append(r.endpoint)
        }
        let fresh = ok.filter { !peers.contains($0) }
        peers = ok
        nearby = ok.count
        fresh.forEach(dial)
    }

    private struct Dialed: Decodable { let session: UInt64, step: Step }
    struct Step: Decodable { let send: String, done: Bool, joined: Bool, received: Int, peer: String }

    private func dial(_ e: NWEndpoint) {
        guard !links.values.contains(where: { $0.endpoint == e }) else { return }
        let link = Link(NWConnection(to: e, using: Self.params), endpoint: e)
        track(link)
        Task {
            do {
                let d: Dialed = try await core.call("session_dial")
                phase = .syncing
                link.begin(session: d.session, first: d.step.send)
            } catch { drop(link) }
        }
    }
    private func accept(_ c: NWConnection) async {
        let link = Link(c, endpoint: nil)
        track(link)
        guard let id: UInt64 = try? await core.call("session_accept") else { return drop(link) }
        link.begin(session: id, first: nil)
    }
    private func track(_ link: Link) {
        links[ObjectIdentifier(link)] = link
        link.onStep = { [weak self] s in
            guard let self else { return }
            if s.joined, self.offer != nil { self.justPaired = s.peer; self.offer = nil; Task { await self.republish() } }
            if s.received > 0 || s.joined { self.onReceived() }
        }
        link.onEnd = { [weak self, weak link] r in
            guard let self, let link else { return }
            self.drop(link)
            switch r {
            case .success: self.phase = .done(.now)
            case .failure(let e as KeysError): self.phase = .failed(e.msg)
            case .failure: if self.phase == .syncing { self.phase = .idle }
            }
        }
    }
    private func drop(_ link: Link) {
        link.close()
        links[ObjectIdentifier(link)] = nil
    }
    private func republish() async {
        if let s = await service() { listener?.service = s }
    }

    // MARK: 配对

    func beginPairing() async throws {
        if listener == nil { start() }
        justPaired = nil
        offer = try await core.call("pair_begin")
        await republish()
    }
    func cancelPairing() {
        guard offer != nil else { return }
        offer = nil
        Task { try? await core.run("pair_cancel"); await republish() }
    }

    /// 新设备一侧：寻找正在等待配对的设备并加入
    func join(code: String) async throws {
        stop()
        var timeout: Task<Void, Never>?
        defer { timeout?.cancel(); joining = nil; browser?.cancel(); browser = nil }
        try await withCheckedThrowingContinuation { (c: CheckedContinuation<Void, Error>) in
            var finished = false
            let done: (Result<Void, Error>) -> Void = { r in
                guard !finished else { return }
                finished = true
                c.resume(with: r)
            }
            joining = (code, done)
            browse()
            timeout = Task {
                try? await Task.sleep(for: .seconds(25))
                guard !Task.isCancelled else { return }
                done(.failure(KeysError(code: "timeout", msg: self.blocked ?? "没有找到正在等待配对的设备。请确认两台设备在同一网络，且另一台正显示配对码。")))
            }
        }
    }
    private func join(_ e: NWEndpoint, _ j: (code: String, done: (Result<Void, Error>) -> Void)) {
        let link = Link(NWConnection(to: e, using: Self.params), endpoint: e)
        links[ObjectIdentifier(link)] = link
        var joined = false
        link.onStep = { if $0.joined { joined = true } }
        link.onEnd = { [weak self, weak link] r in
            if let link { self?.drop(link) }
            switch r {
            case .success: j.done(.success(()))
            // 已经拿到密钥但首次同步中断：保险库可用，之后会自动补齐
            case .failure where joined: j.done(.success(()))
            case .failure(let e as KeysError): j.done(.failure(e))
            case .failure: j.done(.failure(KeysError(code: "pair_code", msg: "配对没有成功，请检查配对码是否正确。")))
            }
        }
        Task {
            do {
                let d: Dialed = try await core.call("session_dial", ["code": j.code, "name": Platform.deviceName, "platform": Platform.name])
                link.begin(session: d.session, first: d.step.send)
            } catch { drop(link); j.done(.failure(error)) }
        }
    }
}

/// 一条连接对应 Rust 里的一个会话
@MainActor
private final class Link {
    let endpoint: NWEndpoint?
    private let conn: NWConnection
    private var session: UInt64 = 0
    private var ended = false
    var onStep: (SyncEngine.Step) -> Void = { _ in }
    var onEnd: (Result<Void, Error>) -> Void = { _ in }

    struct Closed: Error {}

    init(_ c: NWConnection, endpoint: NWEndpoint?) { conn = c; self.endpoint = endpoint }

    func begin(session: UInt64, first: String?) {
        self.session = session
        conn.stateUpdateHandler = { [weak self] st in
            Task { @MainActor in
                switch st {
                case .failed(let e): self?.end(.failure(e))
                case .waiting(let e): self?.end(.failure(e))
                default: break
                }
            }
        }
        conn.start(queue: .main)
        if let first, let d = Data(base64Encoded: first) { conn.send(content: d, completion: .idempotent) }
        read()
    }
    private func read() {
        conn.receive(minimumIncompleteLength: 1, maximumLength: 256 * 1024) { [weak self] data, _, eof, err in
            Task { @MainActor in
                guard let self, !self.ended else { return }
                if let data, !data.isEmpty {
                    do {
                        let s: SyncEngine.Step = try await KeysCore.shared.call("session_feed", ["session": self.session, "data": data.base64EncodedString()])
                        self.onStep(s)
                        if let out = Data(base64Encoded: s.send), !out.isEmpty {
                            // 等最后一批真正发出去再关
                            await withCheckedContinuation { c in
                                self.conn.send(content: out, completion: .contentProcessed { _ in c.resume() })
                            }
                        }
                        if s.done { return self.end(.success(())) }
                    } catch { return self.end(.failure(error)) }
                }
                if eof || err != nil { return self.end(.failure(err ?? Closed() as Error)) }
                self.read()
            }
        }
    }
    private func end(_ r: Result<Void, Error>) {
        guard !ended else { return }
        ended = true
        onEnd(r)
    }
    func close() {
        ended = true
        // 发送 FIN 而不是直接掐断，让对方收完
        conn.send(content: nil, contentContext: .finalMessage, isComplete: true, completion: .contentProcessed { [conn] _ in
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) { conn.cancel() }
        })
        let s = session
        Task { try? await KeysCore.shared.run("session_close", ["session": s]) }
    }
}
