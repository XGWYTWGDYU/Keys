// 后台：唯一能和 Keys 主程序说话的地方。
// 来源（origin）一律取自浏览器给的 sender，从不相信网页自报；网页脚本也拿不到令牌。
const HOST = 'app.jorh5c95ec.bridge'
const SELF = chrome.runtime.getURL('')
chrome.storage.local.setAccessLevel?.({ accessLevel: 'TRUSTED_CONTEXTS' })

let port = null, seq = 0
const waiting = new Map()
const fail = (code, msg) => ({ code, msg })
const OFFLINE = fail('offline', 'Keys 没有运行')

function open() {
  if (port) return port
  const p = chrome.runtime.connectNative(HOST)
  p.onMessage.addListener(m => {
    const w = waiting.get(m.id)
    if (!w) return
    waiting.delete(m.id)
    m.error ? w.reject(m.error) : w.resolve(m.ok)
  })
  p.onDisconnect.addListener(() => {
    void chrome.runtime.lastError
    port = null
    for (const w of waiting.values()) w.reject(OFFLINE)
    waiting.clear()
  })
  return (port = p)
}
async function request(cmd, args) {
  const { token } = await chrome.storage.local.get('token')
  return { ...args, id: ++seq, cmd, token }
}
async function call(cmd, args = {}) {
  const m = await request(cmd, args)
  return new Promise((resolve, reject) => {
    waiting.set(m.id, { resolve, reject })
    try { open().postMessage(m) } catch { waiting.delete(m.id); reject(OFFLINE) }
  })
}
// 需要在 Keys 里点确认的命令会等很久，用单独的连接，不堵住别的请求
async function callAlone(cmd, args) {
  const m = await request(cmd, args)
  alone++
  return new Promise((resolve, reject) => {
    const p = chrome.runtime.connectNative(HOST)
    p.onMessage.addListener(r => { p.disconnect(); r.error ? reject(r.error) : resolve(r.ok) })
    p.onDisconnect.addListener(() => { void chrome.runtime.lastError; reject(OFFLINE) })
    p.postMessage(m)
  }).finally(() => alone--)
}

// MARK: 扩展由 Keys 托管。Keys 升级时会换掉磁盘上的文件，版本不同就重新加载自己
let checked = 0, alone = 0
async function upgrade() {
  if (Date.now() - checked < 20_000) return
  checked = Date.now()
  try {
    const disk = await (await fetch(chrome.runtime.getURL('manifest.json'), { cache: 'no-store' })).json()
    if (disk.version === chrome.runtime.getManifest().version) return
    // 手头有事就等下一次：弹窗开着、等确认、有待保存的登录、刚生成过密码
    const { recent = [], pairing = 0 } = await chrome.storage.session.get(['recent', 'pairing'])
    const busy = waiting.size || alone || pending.size || pairing > Date.now() || Date.now() - (recent[0]?.at || 0) < 600_000
      || (await chrome.runtime.getContexts({ contextTypes: ['POPUP'] })).length
    if (!busy) chrome.runtime.reload()
  } catch { /* 正在替换文件，下次再看 */ }
}
chrome.runtime.onStartup.addListener(upgrade)
chrome.tabs.onActivated.addListener(upgrade)
chrome.tabs.onUpdated.addListener((_, c) => { if (c.status === 'loading') upgrade() })

// MARK: 生成过的密码留一份在内存里，页面关掉也找得回来
async function generate(recipe) {
  return call('generate', { recipe })
}
async function keep(password) {
  const { recent = [] } = await chrome.storage.session.get('recent')
  await chrome.storage.session.set({ recent: [{ password, at: Date.now() }, ...recent.filter(r => r.password !== password)].slice(0, 10) })
}

// MARK: 等待保存的登录，每个标签页最多一条，只在内存里
const pending = new Map()
const FRESH = 90_000
chrome.tabs.onRemoved.addListener(id => pending.delete(id))
async function review(tab) {
  const p = pending.get(tab)
  if (!p || Date.now() - p.at > FRESH) { pending.delete(tab); return null }
  const r = await call('save_check', { origin: p.origin, username: p.username, password: p.password })
  if (r.action === 'none') { pending.delete(tab); return null }
  p.item = r.item
  return { action: r.action, title: r.title, username: p.username, host: new URL(p.origin).host }
}

// MARK: 网页可用的命令
const sameSite = s => s.frameId === 0 || (() => { try { return new URL(s.tab.url).origin === s.origin } catch { return false } })()
const page = {
  match: (m, s) => call('match', { origin: s.origin }),
  // 网页里只能填与来源匹配的登录；银行卡和身份信息必须从扩展弹窗里选
  fill: async (m, s) => {
    const r = await call('fill', { origin: s.origin, item: m.item, picked: false })
    if (r.kind !== 'login') throw fail('origin', '请从工具栏上的 Keys 里填充')
    return r
  },
  generate: m => generate(m.recipe),
  keep: m => keep(String(m.password).slice(0, 256)),
  unlock: () => call('unlock'),
  status: () => call('status'),
  popup: () => chrome.action.openPopup(),
  remember: (m, s) => {
    if (!m.password || m.password.length > 4096) return
    pending.set(s.tab.id, { origin: s.origin, username: String(m.username || '').slice(0, 512), password: m.password, at: Date.now() })
  },
  pending: (m, s) => review(s.tab.id),
  dismiss: (m, s) => { pending.delete(s.tab.id) },
  save: async (m, s) => {
    const p = pending.get(s.tab.id)
    if (!p) throw fail('expired', '已经过期，请手动添加')
    await call('save', { origin: p.origin, username: p.username, password: p.password, item: p.item })
    pending.delete(s.tab.id)
  },
  passkey_list: (m, s) => call('passkey_list', { origin: s.origin, rp_id: m.rp_id, allowed: m.allowed }),
  passkey_get: (m, s) => callAlone('passkey_get', { origin: s.origin, rp_id: m.rp_id, credential_id: m.credential_id, challenge: m.challenge }),
  passkey_create: (m, s) => callAlone('passkey_create', { origin: s.origin, rp_id: m.rp_id, rp_name: m.rp_name, user_handle: m.user_handle, user_name: m.user_name, user_display: m.user_display, challenge: m.challenge, algs: m.algs, excluded: m.excluded }),
}

// MARK: 弹窗可用的命令
const active = async () => (await chrome.tabs.query({ active: true, currentWindow: true }))[0]
const originOf = tab => { try { const u = new URL(tab.url); return /^https?:$/.test(u.protocol) ? u.origin : null } catch { return null } }
const own = {
  status: () => call('status'),
  pair_request: async () => {
    const r = await call('pair_request')
    await chrome.storage.session.set({ pairing: Date.now() + 115_000 })
    return r
  },
  // Keys 弹到前面时浏览器会关掉弹窗：重新打开后直接回到输入连接码
  pairing: async () => ((await chrome.storage.session.get('pairing')).pairing || 0) > Date.now(),
  pair_reset: () => chrome.storage.session.remove('pairing'),
  pair_confirm: async m => {
    const r = await call('pair_confirm', { code: m.code, name: m.name })
    await chrome.storage.local.set({ token: r.token })
    await chrome.storage.session.remove('pairing')
  },
  unlock: () => call('unlock'),
  lock: () => call('lock'),
  list: () => call('list'),
  item: m => call('item', { item: m.item }),
  generate: async m => generate(m.recipe),
  keep: m => keep(m.password),
  recent: async () => (await chrome.storage.session.get('recent')).recent || [],
  here: async () => { const t = await tabInfo(); return { ...t, match: t.origin ? await call('match', { origin: t.origin }) : [] } },
  // 用户在弹窗里亲手选了条目
  fill: async m => {
    const t = await tabInfo()
    if (!t.origin) throw fail('origin', '这个页面不能填充')
    const data = await call('fill', { origin: t.origin, item: m.item, picked: true })
    await toPage(t, { type: 'fill', data })
  },
  insert: async m => {
    const t = await tabInfo()
    if (!t.origin) throw fail('origin', '这个页面不能填充')
    await keep(m.password)
    await toPage(t, { type: 'insert', password: m.password })
  },
}
async function tabInfo() {
  const t = await active()
  return { tab: t?.id, origin: t ? originOf(t) : null }
}
async function toPage(t, msg) {
  let r
  // 带上来源再核对一次，避免查询期间标签页跳走
  try { r = await chrome.tabs.sendMessage(t.tab, { ...msg, origin: t.origin }, { frameId: 0 }) } catch { throw fail('page', '刷新页面后再试一次') }
  if (!r?.filled) throw fail('page', '页面上没有找到可以填的输入框')
}

chrome.runtime.onMessage.addListener((m, s, reply) => {
  if (s.id !== chrome.runtime.id) return
  const mine = !s.tab && s.url?.startsWith(SELF)
  const table = mine ? own : s.tab ? page : null
  const f = table && Object.hasOwn(table, m.cmd) ? table[m.cmd] : null
  if (!f) { reply({ error: fail('unknown', '不支持的操作') }); return }
  if (!mine && m.cmd.startsWith('passkey_') && !sameSite(s)) { reply({ error: fail('origin', '嵌入的页面不能使用通行密钥') }); return }
  Promise.resolve().then(() => f(m, s)).then(ok => reply({ ok: ok ?? null }), e => reply({ error: e?.code ? e : fail('error', String(e?.message || e)) }))
  return true
})

// MARK: 手动召唤生成器：右键菜单与快捷键
chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.create({ id: 'generate', title: '用 Keys 生成密码', contexts: ['editable'] })
})
const summon = (tab, frameId) => chrome.tabs.sendMessage(tab.id, { type: 'generate' }, frameId === undefined ? {} : { frameId }).catch(() => chrome.action.openPopup?.())
chrome.contextMenus.onClicked.addListener((i, tab) => { if (i.menuItemId === 'generate' && tab) summon(tab, i.frameId) })
chrome.commands.onCommand.addListener((c, tab) => { if (c === 'generate' && tab) summon(tab) })
