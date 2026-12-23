import AuthenticationServices

/// 把「哪个网站有哪个用户名」告诉系统，键盘上方才会出现建议。不含任何密码。
enum IdentityIndex {
    static func update() async {
        let store = ASCredentialIdentityStore.shared
        guard await store.state().isEnabled, let all: [Identity] = try? await KeysCore.shared.call("identities") else { return }
        var out: [any ASCredentialIdentity] = []
        for i in all {
            for u in Set(i.urls.map(siteHost)) {
                let service = ASCredentialServiceIdentifier(identifier: u, type: .domain)
                if i.password { out.append(ASPasswordCredentialIdentity(serviceIdentifier: service, user: i.username, recordIdentifier: i.id)) }
                if i.otp { out.append(ASOneTimeCodeCredentialIdentity(serviceIdentifier: service, label: i.username.isEmpty ? i.title : i.username, recordIdentifier: i.id)) }
            }
            for p in i.passkeys {
                guard let cred = Data(b64url: p.credential_id), let user = Data(b64url: p.user_handle) else { continue }
                out.append(ASPasskeyCredentialIdentity(relyingPartyIdentifier: p.rp_id, userName: p.user_name, credentialID: cred, userHandle: user, recordIdentifier: i.id))
            }
        }
        try? await store.replaceCredentialIdentities(out)
    }
    static func clear() async { try? await ASCredentialIdentityStore.shared.removeAllCredentialIdentities() }
}
