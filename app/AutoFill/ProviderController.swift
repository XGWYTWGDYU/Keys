import AuthenticationServices
import SwiftUI

/// 系统自动填充扩展：密码、验证码、通行密钥的提供与保存。
/// 它是独立进程，每次都需要自己解锁，不与主程序共享明文。
final class ProviderController: ASCredentialProviderViewController {
    private let model = ProviderModel()

    override func viewDidLoad() {
        super.viewDidLoad()
        model.controller = self
        let root = ProviderView(model: model).tint(Ink.text)
        #if os(iOS)
        let host = UIHostingController(rootView: root)
        #else
        let host = NSHostingController(rootView: root)
        preferredContentSize = .init(width: 420, height: 480)
        #endif
        addChild(host)
        host.view.frame = view.bounds
        #if os(iOS)
        host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        #else
        host.view.autoresizingMask = [.width, .height]
        #endif
        view.addSubview(host.view)
        #if os(iOS)
        host.didMove(toParent: self)
        #endif
    }

    // 界面真正出现之前弹面容识别会直接失败
    #if os(iOS)
    override func viewDidAppear(_ animated: Bool) { super.viewDidAppear(animated); model.appeared() }
    override func viewDidDisappear(_ animated: Bool) { super.viewDidDisappear(animated); model.disappeared() }
    #else
    override func viewDidAppear() { super.viewDidAppear(); model.appeared() }
    override func viewDidDisappear() { super.viewDidDisappear(); model.disappeared() }
    #endif

    // MARK: 用户主动打开列表
    override func prepareCredentialList(for ids: [ASCredentialServiceIdentifier]) { model.begin(.list(ids.map(\.identifier))) }
    override func prepareCredentialList(for ids: [ASCredentialServiceIdentifier], requestParameters p: ASPasskeyCredentialRequestParameters) {
        model.begin(.list(ids.map(\.identifier), passkey: p))
    }
    override func prepareOneTimeCodeCredentialList(for ids: [ASCredentialServiceIdentifier]) { model.begin(.codes(ids.map(\.identifier))) }
    #if os(iOS)
    override func prepareInterfaceForUserChoosingTextToInsert() { model.begin(.text) }
    #endif
    override func prepareInterfaceForExtensionConfiguration() { model.begin(.configure) }

    // MARK: 用户点了键盘上方的建议
    override func provideCredentialWithoutUserInteraction(for request: any ASCredentialRequest) {
        // 扩展进程刚启动时必然是锁定的，交给有界面的路径去解锁
        fail(.userInteractionRequired)
    }
    override func prepareInterfaceToProvideCredential(for request: any ASCredentialRequest) { model.begin(.provide(request)) }

    // MARK: 注册通行密钥
    override func prepareInterface(forPasskeyRegistration request: any ASCredentialRequest) {
        guard let r = request as? ASPasskeyCredentialRequest else { return fail(.failed) }
        guard r.supportedAlgorithms.isEmpty || r.supportedAlgorithms.contains(where: { [-49, -50, -48, -7].contains($0.rawValue) }) else { return fail(.failed) }
        model.begin(.register(r))
    }

    // MARK: 保存与生成密码（iOS 26.2 起）
    #if os(iOS)
    @available(iOS 26.2, *)
    override func performWithoutUserInteractionIfPossible(savePasswordRequest: ASSavePasswordRequest) { fail(.userInteractionRequired) }
    @available(iOS 26.2, *)
    override func prepareInterface(for savePasswordRequest: ASSavePasswordRequest) {
        model.begin(.save(site: savePasswordRequest.serviceIdentifier.identifier, user: savePasswordRequest.credential.user, password: savePasswordRequest.credential.password))
    }
    @available(iOS 26.2, *)
    override func performWithoutUserInteraction(generatePasswordsRequest: ASGeneratePasswordsRequest) {
        // 生成不需要解锁
        Task {
            guard let s: Strength = try? await KeysCore.shared.call("generate", ["recipe": ["length": 20]]), let p = s.password else { return fail(.failed) }
            await extensionContext.completeGeneratePasswordRequest(results: [.init(kind: .strong, value: p)])
        }
    }
    #endif

    func fail(_ c: ASExtensionError.Code) { extensionContext.cancelRequest(withError: ASExtensionError(c)) }
}

@MainActor
final class ProviderModel: ObservableObject {
    enum Job {
        case list([String], passkey: ASPasskeyCredentialRequestParameters? = nil), codes([String]), text, configure
        case provide(any ASCredentialRequest), register(ASPasskeyCredentialRequest)
        case save(site: String, user: String, password: String)
    }
    weak var controller: ProviderController?
    let core = KeysCore.shared
    @Published var job: Job?
    @Published var state = "loading"
    @Published var error: String?
    @Published var busy = false
    @Published var all: [Summary] = []
    @Published var matched: [String] = []
    @Published var passkeys: [(item: Identity, pk: Identity.PK)] = []

    private var ctx: ASCredentialProviderExtensionContext? { controller?.extensionContext }

    func begin(_ j: Job) {
        job = j
        asked = false; error = nil; state = "loading"
        Task {
            // 系统会复用扩展进程。每次请求都重新验证，上一次的解锁不算数
            try? await core.run("lock")
            state = (try? await core.call("status", as: Status.self))?.state ?? "empty"
            await autoDevice()
        }
    }
    private var visible = false, asked = false
    func disappeared() { visible = false; all = []; passkeys = []; matched = []; Task { try? await core.run("lock") } }
    func appeared() { visible = true; Task { await autoDevice() } }
    /// 状态已读到、界面也已出现，两者都满足才自动弹一次
    private func autoDevice() async {
        guard visible, !asked, state == "locked" else { return }
        asked = true
        await device()
    }
    func cancel() { controller?.fail(.userCanceled) }

    func device() async {
        guard DeviceUnlock.enabled, let k = try? await DeviceUnlock.open(reason: "填充你的登录信息") else { return }
        await enter("unlock_key", ["key": k.base64EncodedString()])
    }
    func password(_ p: String) async { await enter("unlock", ["password": p]) }
    private func enter(_ op: String, _ a: [String: Any?]) async {
        busy = true; error = nil
        defer { busy = false }
        do { let s: Status = try await core.call(op, a); state = s.state; await proceed() } catch { self.error = error.localizedDescription }
    }

    private func proceed() async {
        do {
            switch job {
            case .provide(let r): try await provide(r)
            case .configure: ctx?.completeExtensionConfigurationRequest()
            case .list(let sites, let p):
                all = try await core.call("list")
                matched = try await core.call("match", ["sites": sites])
                if let p {
                    let ids: [Identity] = try await core.call("identities")
                    passkeys = ids.flatMap { i in i.passkeys.filter { $0.rp_id == p.relyingPartyIdentifier && (p.allowedCredentials.isEmpty || p.allowedCredentials.contains(Data(b64url: $0.credential_id) ?? Data())) }.map { (i, $0) } }.reversed()
                }
            case .codes(let sites):
                all = try await core.call("list", as: [Summary].self).filter(\.otp)
                matched = try await core.call("match", ["sites": sites, "otp": true])
            case .text: all = try await core.call("list")
            default: break
            }
        } catch { self.error = error.localizedDescription }
    }

    private func provide(_ r: any ASCredentialRequest) async throws {
        if let p = r as? ASPasskeyCredentialRequest, let id = p.credentialIdentity as? ASPasskeyCredentialIdentity {
            return try await assert(rp: id.relyingPartyIdentifier, credential: id.credentialID.b64url, hash: p.clientDataHash)
        }
        guard let rec = r.credentialIdentity.recordIdentifier else { controller?.fail(.credentialIdentityNotFound); return }
        let i: Loaded = try await core.call("get", ["id": rec])
        if r.type == .oneTimeCode { try await code(i.item) } else { ctx?.completeRequest(withSelectedCredential: .init(user: i.item.value("username"), password: i.item.value("password"))) }
    }
    private struct Assertion: Decodable { var auth_data: String, signature: String, user_handle: String }
    private func assert(rp: String, credential: String, hash: Data) async throws {
        let a: Assertion = try await core.call("passkey_assert", ["rp_id": rp, "credential_id": credential, "client_hash": hash.b64url])
        await ctx?.completeAssertionRequest(using: ASPasskeyAssertionCredential(userHandle: Data(b64url: a.user_handle)!, relyingParty: rp, signature: Data(b64url: a.signature)!, clientDataHash: hash, authenticatorData: Data(b64url: a.auth_data)!, credentialID: Data(b64url: credential)!))
    }
    private func code(_ i: Item) async throws {
        guard let s = i.fields.first(where: { $0.kind == "otp" })?.value else { return }
        let t: Totp = try await core.call("totp", ["secret": s])
        await ctx?.completeOneTimeCodeRequest(using: .init(code: t.code))
    }

    func attempt(_ f: () async throws -> Void) async { do { try await f() } catch { self.error = error.localizedDescription } }

    func choose(_ s: Summary) async {
        await attempt {
            let i = try await core.call("get", ["id": s.id], as: Loaded.self).item
            if case .codes = job { return try await code(i) }
            #if os(iOS)
            if case .text = job {
                let v = s.kind == "card" ? i.value("number") : !i.value("password").isEmpty ? i.value("password") : i.value("username")
                await ctx?.completeRequest(withTextToInsert: v)
                return
            }
            #endif
            ctx?.completeRequest(withSelectedCredential: .init(user: i.value("username"), password: i.value("password")))
        }
    }
    /// 在任意 App 的输入框里手动召唤：生成、存库、插入。先存后插，绝不会丢
    func generateAndInsert() async {
        #if os(iOS)
        await attempt {
            guard let p = try await core.call("generate", ["recipe": ["length": 20]], as: Strength.self).password else { return }
            var i = Item()
            i.kind = "password"
            i.title = "生成的密码 \(Date.now.formatted(.dateTime.month().day().hour().minute()))"
            i.fields = [.init(id: "password", label: "密码", kind: "secret", value: p)]
            let _: String = try await core.call("save", ["item": i.json])
            await ctx?.completeRequest(withTextToInsert: p)
        }
        #endif
    }
    func choose(passkey p: Identity.PK) async {
        guard case .list(_, let params?) = job else { return }
        await attempt { try await assert(rp: p.rp_id, credential: p.credential_id, hash: params.clientDataHash) }
    }
    private struct Created: Decodable { var credential_id: String, attestation_object: String }
    func register() async {
        guard case .register(let r) = job, let id = r.credentialIdentity as? ASPasskeyCredentialIdentity else { return }
        busy = true
        defer { busy = false }
        await attempt {
            if #available(iOS 18, macOS 15, *), let ex = r.excludedCredentials, !ex.isEmpty {
                let mine = try await core.call("identities", as: [Identity].self).flatMap(\.passkeys).map(\.credential_id)
                if ex.contains(where: { mine.contains($0.credentialID.b64url) }) { controller?.fail(.matchedExcludedCredential); return }
            }
            let c: Created = try await core.call("passkey_create", ["rp_id": id.relyingPartyIdentifier, "rp_name": id.relyingPartyIdentifier, "user_handle": id.userHandle.b64url, "user_name": id.userName, "user_display": id.userName, "algs": r.supportedAlgorithms.map(\.rawValue)])
            Task { await IdentityIndex.update() } // 扩展里系统可能永远不回调，不能等它；主程序下次打开时会补上
            await ctx?.completeRegistrationRequest(using: ASPasskeyRegistrationCredential(relyingParty: id.relyingPartyIdentifier, clientDataHash: r.clientDataHash, credentialID: Data(b64url: c.credential_id)!, attestationObject: Data(b64url: c.attestation_object)!))
        }
    }
    func save() async {
        guard case .save(let site, let user, let password) = job else { return }
        await attempt {
            let ids: [String] = try await core.call("match", ["sites": [site]])
            var item = Item()
            item.title = siteHost(site); item.urls = [site.contains("://") ? site : "https://\(site)"]
            item.fields = [.init(id: "username", label: "用户名", kind: "text", value: user), .init(id: "password", label: "密码", kind: "secret", value: password)]
            for id in ids {
                let old = try await core.call("get", ["id": id], as: Loaded.self).item
                let name = old.value("username")
                // 系统填入强密码时先存一次（没有用户名），提交表单后再存一次，两次要落在同一条上
                if name.caseInsensitiveCompare(user) == .orderedSame || (old.value("password") == password && (name.isEmpty || user.isEmpty)) {
                    item = old
                    if let i = item.fields.firstIndex(where: { $0.id == "password" }) { item.fields[i].value = password } else { item.fields.append(.init(id: "password", label: "密码", kind: "secret", value: password)) }
                    if !user.isEmpty {
                        if let i = item.fields.firstIndex(where: { $0.id == "username" }) { item.fields[i].value = user } else { item.fields.insert(.init(id: "username", label: "用户名", kind: "text", value: user), at: 0) }
                    }
                    break
                }
            }
            let _: String = try await core.call("save", ["item": item.json])
            Task { await IdentityIndex.update() } // 扩展里系统可能永远不回调，不能等它；主程序下次打开时会补上
            #if os(iOS)
            if #available(iOS 26.2, *) { await ctx?.completeSavePasswordRequest() }
            #endif
        }
    }
}

struct ProviderView: View {
    @ObservedObject var model: ProviderModel
    @State private var password = ""
    @State private var query = ""

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                KeyLogo().foregroundStyle(Ink.onBrass).frame(width: 9, height: 18).frame(width: 32, height: 32).background(Ink.brass, in: .rect(cornerRadius: 10, style: .continuous))
                Text("Keys").font(.system(size: 20, weight: .semibold))
                Spacer()
                Button("取消") { model.cancel() }.font(.system(size: 16, weight: .semibold)).buttonStyle(.plain).frame(minHeight: 44)
            }
            .padding(.horizontal, 20).padding(.top, 14)
            if let e = model.error { Text(e).font(.system(size: 15, weight: .semibold)).foregroundStyle(Ink.bad).padding(.horizontal, 20).padding(.top, 8) }
            switch model.state {
            case "loading": Spacer()
            case "empty": Empty(icon: "key", title: "还没有保险库", text: "请先打开 Keys 创建。").frame(maxHeight: .infinity)
            case "locked": unlock
            default: content
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity).background(Ink.bg.ignoresSafeArea()).foregroundStyle(Ink.text)
    }
    private var unlock: some View {
        VStack(spacing: 12) {
            Spacer()
            Text("解锁以继续").font(.system(size: 26, weight: .semibold)).padding(.bottom, 12)
            SecretInput(prompt: "主密码", text: $password) { go() }
            Button(model.busy ? "正在解锁…" : "解锁", action: go).buttonStyle(BigButton()).disabled(password.isEmpty || model.busy)
            if DeviceUnlock.enabled { Button { Task { await model.device() } } label: { Label("使用\(DeviceUnlock.name)", systemImage: DeviceUnlock.icon) }.buttonStyle(BigButton(kind: .quiet)) }
            Spacer()
        }
        .padding(.horizontal, 24)
    }
    private func go() { let p = password; password = ""; Task { await model.password(p) } }

    @ViewBuilder private var content: some View {
        switch model.job {
        case .register(let r):
            let id = r.credentialIdentity as? ASPasskeyCredentialIdentity
            confirm(icon: "person.badge.key.fill", title: "创建通行密钥", lines: [id?.relyingPartyIdentifier ?? "", id?.userName ?? ""], button: "保存到 Keys") { await model.register() }
        case .save(let site, let user, _):
            confirm(icon: "key.horizontal.fill", title: "保存登录", lines: [siteHost(site), user], button: "保存") { await model.save() }
        case .provide: ProgressView().frame(maxHeight: .infinity)
        default: list
        }
    }
    private func confirm(icon: String, title: String, lines: [String], button: String, _ act: @escaping () async -> Void) -> some View {
        VStack(spacing: 10) {
            Spacer()
            Image(systemName: icon).font(.system(size: 38, weight: .medium)).foregroundStyle(Ink.onBrass).frame(width: 104, height: 104).background(Ink.brass, in: .rect(cornerRadius: 32, style: .continuous)).padding(.bottom, 14)
            Text(title).font(.system(size: 26, weight: .semibold))
            ForEach(lines.filter { !$0.isEmpty }, id: \.self) { Text($0).font(.system(size: 17)).foregroundStyle(Ink.sub) }
            Spacer()
            Button(button) { Task { await act() } }.buttonStyle(BigButton()).disabled(model.busy)
        }
        .padding(24)
    }
    private var list: some View {
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 0) {
                Input(prompt: "搜索", text: $query).padding(.horizontal, 20).padding(.vertical, 10)
                if case .text = model.job, query.isEmpty {
                    Button { Task { await model.generateAndInsert() } } label: { Label("生成新密码", systemImage: "dice") }.buttonStyle(BigButton(kind: .brass)).padding(.horizontal, 20).padding(.bottom, 10)
                }
                if query.isEmpty {
                    ForEach(model.passkeys, id: \.pk.credential_id) { p in
                        row(title: p.item.title, sub: "通行密钥 · \(p.pk.user_name)", kind: "login", key: true) { await model.choose(passkey: p.pk) }
                    }
                    let hits = model.matched.compactMap { id in model.all.first { $0.id == id } }
                    ForEach(hits) { s in row(title: s.title, sub: s.subtitle, kind: s.kind, key: false) { await model.choose(s) } }
                    if !hits.isEmpty || !model.passkeys.isEmpty { SectionTitle("其他").padding(.horizontal, 14) }
                }
                ForEach(rest) { s in row(title: s.title, sub: s.subtitle, kind: s.kind, key: false) { await model.choose(s) } }
            }
        }
    }
    private var rest: [Summary] {
        var text = false
        if case .text = model.job { text = true }
        return model.all.filter { $0.trashed == nil && (text ? $0.kind != "note" : ["login", "password"].contains($0.kind)) && (query.isEmpty ? !model.matched.contains($0.id) : $0.search.contains(query.lowercased())) }
            .sorted { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
    }
    private func row(title: String, sub: String, kind: String, key: Bool, _ act: @escaping () async -> Void) -> some View {
        Button { Task { await act() } } label: {
            HStack(spacing: 14) {
                Tile(title: title, kind: kind, icon: kind == "card" ? "creditcard" : "key.horizontal", size: 42)
                VStack(alignment: .leading, spacing: 2) { Text(title).font(.system(size: 16, weight: .semibold)); if !sub.isEmpty { Text(sub).font(.system(size: 14)).foregroundStyle(Ink.sub) } }.lineLimit(1)
                Spacer()
                if key { Image(systemName: "person.badge.key.fill") }
            }
            .padding(.horizontal, 20).frame(minHeight: 62).contentShape(.rect)
        }
        .buttonStyle(PressStyle())
    }
}
