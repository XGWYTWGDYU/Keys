// 运行在网页环境里：接管 navigator.credentials，Keys 不处理的一律交还浏览器。
// 这里拿不到任何密钥或令牌，clientDataJSON 也由主程序生成，网页改了这段代码也得不到更多东西。
(() => {
  const C = window.CredentialsContainer?.prototype
  if (!C || !window.PublicKeyCredential || !isSecureContext) return
  const real = { create: C.create, get: C.get }
  const post = window.postMessage.bind(window), listen = window.addEventListener.bind(window), unlisten = window.removeEventListener.bind(window)
  const bytes = b => b instanceof ArrayBuffer ? new Uint8Array(b) : new Uint8Array(b.buffer, b.byteOffset, b.byteLength)
  const enc = b => { let s = ''; for (const x of bytes(b)) s += String.fromCharCode(x); return btoa(s).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '') }
  const dec = s => Uint8Array.from(atob(s.replace(/-/g, '+').replace(/_/g, '/')), c => c.charCodeAt(0)).buffer

  function ask(op, q, signal) {
    return new Promise((resolve, reject) => {
      const id = crypto.randomUUID()
      // 扩展被停用或更新时没有人应答，半秒内交还浏览器；有人应答后就不限时，用户可能正在看
      const abort = () => { end(); reject(signal.reason) }
      const orphan = setTimeout(() => { end(); resolve({ native: true }) }, 500)
      const end = () => { clearTimeout(orphan); if (op === 'offer') post({ keys: 'drop', id }, location.origin); unlisten('message', on); signal?.removeEventListener('abort', abort) }
      const on = e => {
        if (e.source !== window || e.data?.id !== id) return
        if (e.data.keys === 'ack') clearTimeout(orphan)
        if (e.data.keys === 'answer') { end(); resolve(e.data) }
      }
      listen('message', on)
      signal?.addEventListener('abort', abort)
      post({ keys: 'ask', id, op, q }, location.origin)
    })
  }
  const make = (proto, own) => Object.create(proto, Object.fromEntries(Object.entries(own).map(([k, value]) => [k, { value, enumerable: true, configurable: true }])))
  function credential(r, response, ext, json) {
    return make(PublicKeyCredential.prototype, {
      id: r.credential_id, rawId: dec(r.credential_id), type: 'public-key', authenticatorAttachment: 'platform', response,
      getClientExtensionResults: () => ext,
      toJSON: () => ({ id: r.credential_id, rawId: r.credential_id, type: 'public-key', authenticatorAttachment: 'platform', clientExtensionResults: ext, response: json }),
    })
  }
  const refused = r => r.error === 'excluded' ? new DOMException('The user attempted to register an authenticator that contains one of the credentials already registered with the relying party.', 'InvalidStateError') : new DOMException('The operation either timed out or was not allowed.', 'NotAllowedError')
  const embedded = window !== window.top

  // ML-DSA-65 / 87 / 44（后量子），网站都不接受时才是 ES256
  const ALGS = [-49, -50, -48, -7]

  C.create = async function create(o) {
    const p = o?.publicKey
    const mine = p && !embedded && !o.signal?.aborted && o.mediation !== 'conditional' && p.challenge && p.user?.id && p.authenticatorSelection?.authenticatorAttachment !== 'cross-platform' && (!p.pubKeyCredParams?.length || p.pubKeyCredParams.some(x => ALGS.includes(x.alg)))
    if (!mine) return real.create.call(this, o)
    const r = await ask('create', {
      rp_id: p.rp?.id || location.hostname, rp_name: p.rp?.name || '', challenge: enc(p.challenge), user_handle: enc(p.user.id),
      user_name: p.user.name || '', user_display: p.user.displayName || '', algs: (p.pubKeyCredParams || []).map(x => x.alg), excluded: (p.excludeCredentials || []).map(c => enc(c.id)),
    }, o.signal)
    if (r.native) return real.create.call(this, o)
    if (r.error) throw refused(r)
    const k = r.ok, ext = p.extensions?.credProps ? { credProps: { rk: true } } : {}, transports = ['hybrid', 'internal']
    return credential(k, make(AuthenticatorAttestationResponse.prototype, {
      clientDataJSON: dec(k.client_data), attestationObject: dec(k.attestation_object),
      getTransports: () => [...transports], getAuthenticatorData: () => dec(k.auth_data), getPublicKey: () => dec(k.public_key), getPublicKeyAlgorithm: () => k.alg,
    }), ext, { clientDataJSON: k.client_data, attestationObject: k.attestation_object, authenticatorData: k.auth_data, publicKey: k.public_key, publicKeyAlgorithm: k.alg, transports })
  }
  C.get = async function get(o) {
    const p = o?.publicKey
    if (!p || embedded || o.signal?.aborted || !p.challenge) return real.get.call(this, o)
    const q = { rp_id: p.rpId || location.hostname, challenge: enc(p.challenge), allowed: (p.allowCredentials || []).map(c => enc(c.id)) }
    // 「条件式」请求在页面加载时静默发起：浏览器和 Keys 同时等着，用户在输入框的菜单里选了谁就用谁
    if (o.mediation === 'conditional') return either(this, o, q)
    const r = await ask('get', q, o.signal)
    if (r.native) return real.get.call(this, o)
    if (r.error) throw refused(r)
    return assertion(r.ok)
  }
  async function either(self, o, q) {
    const native = new AbortController(), keys = new AbortController(), quit = () => { native.abort(o.signal.reason); keys.abort(o.signal.reason) }
    o.signal?.addEventListener('abort', quit)
    const theirs = real.get.call(self, { ...o, signal: native.signal })
    // Keys 没人应答就只等浏览器；浏览器不支持时也还能等 Keys
    const ours = ask('offer', q, keys.signal).then(r => { if (!r.ok) throw new Error('native'); return assertion(r.ok) })
    theirs.catch(() => {}); ours.catch(() => {})
    try { return await Promise.any([theirs, ours]) } catch { return await theirs } finally { o.signal?.removeEventListener('abort', quit); native.abort(); keys.abort() }
  }
  function assertion(k) {
    return credential(k, make(AuthenticatorAssertionResponse.prototype, {
      clientDataJSON: dec(k.client_data), authenticatorData: dec(k.auth_data), signature: dec(k.signature), userHandle: dec(k.user_handle),
    }), {}, { clientDataJSON: k.client_data, authenticatorData: k.auth_data, signature: k.signature, userHandle: k.user_handle })
  }
})()
