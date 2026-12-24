// 网页里的部分：识别输入框、浮层菜单、生成密码、提示保存、通行密钥的选择。
// 浮层放在封闭的 shadow DOM 里；只响应用户的真实操作，且浮层被网页遮挡或弄透明时不接受点击。
(() => {
  const { h, icon, tile, generator, send, CSS } = KeysUI
  const top = window === window.top

  // MARK: 识别输入框
  const words = e => [e.name, e.id, e.placeholder, e.getAttribute('aria-label'), ...[...(e.labels || [])].map(l => l.textContent)].join(' ').toLowerCase().slice(0, 300)
  const auto = e => (e.getAttribute('autocomplete') || '').toLowerCase().split(/\s+/)
  const visible = e => { const r = e.getBoundingClientRect(); return r.width > 20 && r.height > 8 && getComputedStyle(e).visibility !== 'hidden' }
  const usable = e => e instanceof HTMLInputElement && !e.disabled && !e.readOnly
  const TEXT = new Set(['text', 'email', 'tel', 'number', 'search', 'url', ''])
  // 没有 <form> 的页面：往上找到包含所有相关输入框的最近一层
  function scope(e) {
    if (e.form) return e.form
    for (let p = e.parentElement; p; p = p.parentElement) if (p.querySelectorAll('input').length > 1 || p === document.body) return p
    return e.getRootNode()
  }
  const inputs = s => [...s.querySelectorAll('input')].filter(e => usable(e) && visible(e))
  const secrets = s => inputs(s).filter(e => e.type === 'password' || e.dataset.keysSecret)
  function kind(e) {
    if (!usable(e)) return null
    const a = auto(e), w = words(e)
    if (e.type === 'password' || e.dataset.keysSecret) {
      if (a.includes('new-password')) return 'new'
      if (a.includes('current-password')) return 'login'
      if (/cvv|cvc|csc|安全码|pin\b/.test(w)) return null
      if (/current|old|当前|原密码|旧密码/.test(w)) return 'login'
      if (/new|confirm|repeat|again|re-?type|verify|确认|重复|再次|新密码|设置密码/.test(w)) return 'new'
      const all = secrets(scope(e))
      if (all.length >= 3) return all.indexOf(e) === 0 ? 'login' : 'new'
      if (all.length === 2) return 'new'
      const s = scope(e)
      return s instanceof HTMLFormElement && /sign-?up|regist|create.?account|join/.test(`${s.id} ${s.className} ${s.getAttribute('action')} ${s.name}`.toLowerCase()) ? 'new' : 'login'
    }
    if (!TEXT.has(e.type)) return null
    if (a.includes('one-time-code') || /\botp\b|2fa|totp|one.?time|动态码|两步验证/.test(w)) return 'otp'
    if (a.some(x => x.startsWith('cc-'))) return null
    if (a.includes('username') || a.includes('webauthn')) return 'user'
    if (e.type === 'search') return null
    if (/user.?name|login|account|账号|帐号|用户名/.test(w)) return 'user'
    if ((e.type === 'email' || /e-?mail|phone|邮箱|手机/.test(w) || a.includes('email')) && secrets(scope(e)).length) return 'user'
    return null
  }
  const userOf = s => { const all = inputs(s); return all.find(e => kind(e) === 'user') || all.slice(0, all.findIndex(e => e.type === 'password') + 1).reverse().find(e => TEXT.has(e.type)) }

  let filling = false // 填充时会逐个聚焦输入框，这时不要自动弹出菜单
  function put(e, v) {
    filling = true
    try { e.focus({ preventScroll: true }) } finally { filling = false }
    // 绕过 React 之类框架对 value 的拦截，否则它们以为什么都没变
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(e, v)
    e.dispatchEvent(new InputEvent('input', { bubbles: true, composed: true, inputType: 'insertReplacementText' }))
    e.dispatchEvent(new Event('change', { bubbles: true }))
  }
  function fillLogin(d, near) {
    const s = near ? scope(near) : secrets(document)[0] ? scope(secrets(document)[0]) : document
    let n = 0
    const u = userOf(s) || (near && kind(near) === 'user' ? near : null), p = secrets(s).find(e => kind(e) === 'login'), o = inputs(s).find(e => kind(e) === 'otp')
    if (u && d.username) { put(u, d.username); n++ }
    if (p && d.password) { put(p, d.password); n++ }
    if (o && d.code) { put(o, d.code.code); n++ }
    // 用户在弹窗里选了一条，但页面上只有认不出的密码框
    if (!n && d.password && secrets(document)[0]) { put(secrets(document)[0], d.password); n++ }
    return n > 0
  }
  function fillNew(password, near) {
    const s = near ? scope(near) : document
    const all = secrets(s).filter(e => kind(e) === 'new')
    const to = near && !all.includes(near) ? [near] : all
    to.forEach(e => put(e, password))
    if (to.length) { send('keep', { password }).catch(() => {}); remember(scope(to[0])) }
    return to.length > 0
  }
  const FIELDS = {
    'cc-name': ['holder', /card.?holder|name.?on.?card|持卡人/], 'cc-number': ['number', /card.?num|卡号/], 'cc-exp': ['expires', /expir|有效期/],
    'cc-exp-month': ['expires', /exp.*month/], 'cc-exp-year': ['expires', /exp.*year/], 'cc-csc': ['cvv', /cvv|cvc|csc|security.?code|安全码/],
  }
  const PERSON = { name: 'name', 'given-name': 'given', 'family-name': 'family', email: 'email', tel: 'phone', organization: 'company', 'street-address': 'address', 'address-line1': 'address', 'address-level2': 'city', 'address-level1': 'state', 'postal-code': 'postcode', country: 'country', 'country-name': 'country', bday: 'birthday' }
  function fillFields(k, f) {
    let n = 0
    for (const e of document.querySelectorAll('input,select,textarea')) {
      if (e.disabled || e.readOnly || !visible(e)) continue
      const a = auto(e), w = words(e)
      let v
      if (k === 'card') {
        const key = Object.keys(FIELDS).find(x => a.includes(x)) || Object.keys(FIELDS).find(x => FIELDS[x][1].test(w))
        if (!key) continue
        v = f[FIELDS[key][0]]
        if (v && key.startsWith('cc-exp')) {
          const [y, m] = v.split('-')
          if (!m) continue
          v = key === 'cc-exp-month' ? m : key === 'cc-exp-year' ? (e.maxLength === 2 ? y.slice(2) : y) : `${m}/${e.maxLength >= 7 ? y : y.slice(2)}`
        }
      } else { const key = Object.keys(PERSON).find(x => a.includes(x)); v = key && f[PERSON[key]] }
      if (!v) continue
      if (e instanceof HTMLSelectElement) {
        const o = [...e.options].find(o => o.value === v || o.value === String(+v) || o.textContent.trim() === v)
        if (!o) continue
        e.value = o.value; e.dispatchEvent(new Event('change', { bubbles: true }))
      } else if (e instanceof HTMLInputElement) put(e, v)
      else { e.value = v; e.dispatchEvent(new Event('input', { bubbles: true })) }
      n++
    }
    return n > 0
  }

  // MARK: 浮层
  const sheet = new CSSStyleSheet()
  sheet.replaceSync(CSS + `
:host{all:initial;position:fixed!important;inset:var(--y,0) auto auto var(--x,0)!important;margin:0!important;padding:0!important;border:0!important;background:none!important;overflow:visible!important;z-index:2147483647!important;font:15px/1.35 -apple-system,system-ui,sans-serif;color:var(--text)}
.box{background:var(--bg);color:var(--text);border-radius:20px;box-shadow:0 0 0 1px var(--line),0 16px 48px #0004;padding:8px;width:320px;max-width:calc(100vw - 16px);max-height:min(520px,calc(100vh - 16px));overflow:auto}
.pad{padding:8px}
.gen .acts{position:sticky;bottom:-8px;margin:0 -8px -8px;padding:8px;background:var(--bg)}
.badge{width:28px;height:28px;border-radius:9px;background:var(--brass);color:#0b0b0c;display:grid;place-items:center}
.foot{display:flex;gap:4px;border-top:1px solid var(--line);margin:8px 2px 0;padding-top:8px}
.foot button{flex:1;display:flex;align-items:center;justify-content:center;gap:6px;min-height:38px;border-radius:11px;font-size:14px;font-weight:600}
.foot button:hover{background:var(--card)}
.head{display:flex;gap:12px;align-items:center;margin-bottom:14px}
.head b{display:block;font-size:17px;font-weight:600}
.head div span{color:var(--sub);font-size:14px;overflow-wrap:anywhere}
.logo{flex:none;width:40px;height:40px;border-radius:13px;background:var(--brass);color:#0b0b0c;display:grid;place-items:center}
.sub{color:var(--sub);font-size:14px;padding:6px 10px}
`)
  class Layer {
    constructor() {
      this.host = document.createElement('keys-layer')
      this.root = this.host.attachShadow({ mode: 'closed' })
      this.root.adoptedStyleSheets = [sheet]
      // 网页可能用透明或遮挡骗用户点击。浏览器报告「确实可见」之前，点击一律无效
      this.seen = false
      if ('trackVisibility' in IntersectionObserverEntry.prototype || 'isVisible' in IntersectionObserverEntry.prototype) {
        this.io = new IntersectionObserver(l => { this.seen = l.at(-1).isVisible }, { threshold: [0.95], trackVisibility: true, delay: 100 })
      } else this.seen = true
      const guard = e => { if (!e.isTrusted || !this.seen) { e.stopImmediatePropagation(); e.preventDefault() } }
      this.root.addEventListener('click', guard, true)
      // 键盘和点击不漏给网页
      for (const t of ['keydown', 'keyup', 'keypress', 'input', 'click', 'pointerdown', 'mousedown', 'focusin']) this.root.addEventListener(t, e => { if (t !== 'keydown' || e.key !== 'Escape') e.stopPropagation() })
      this.root.addEventListener('keydown', e => {
        if (e.key === 'Escape') { e.stopPropagation(); this.onescape?.() }
        if ((e.key === 'ArrowDown' || e.key === 'ArrowUp') && e.target.type !== 'range') {
          const b = [...this.root.querySelectorAll('button')], i = b.indexOf(this.root.activeElement)
          b[(i + (e.key === 'ArrowDown' ? 1 : -1) + b.length) % b.length]?.focus(); e.preventDefault()
        }
      })
      this.root.addEventListener('mousedown', e => { if (e.target.type !== 'range') e.preventDefault() }) // 点浮层不让输入框失焦
    }
    show(...kids) {
      this.root.replaceChildren(...kids)
      if (!this.host.isConnected) {
        document.documentElement.append(this.host)
        // 放进顶层，盖住网页自己的对话框
        try { this.host.popover = 'manual'; this.host.showPopover() } catch { /* 旧版本退回 z-index */ }
        this.io?.observe(this.host)
      }
    }
    move(x, y) { this.host.style.setProperty('--x', `${x}px`); this.host.style.setProperty('--y', `${y}px`) }
    hide() { this.io?.unobserve(this.host); if (this.io) this.seen = false; this.host.remove() }
    get on() { return this.host.isConnected }
  }

  const badge = new Layer(), menu = new Layer(), bar = new Layer()
  let field = null, view = null, turn = 0
  let waiting = null // 网页在等的「条件式」通行密钥请求，选项放进输入框的菜单
  menu.onescape = () => { close(); field?.focus() }

  function place() {
    if (!field?.isConnected || !visible(field)) return leave()
    const r = field.getBoundingClientRect()
    if (r.bottom < 0 || r.top > innerHeight) { badge.host.style.display = 'none' } else badge.host.style.display = ''
    badge.move(r.right - 28 - Math.max(6, Math.min(10, (r.height - 28) / 2)), r.top + (r.height - 28) / 2)
    if (menu.on) {
      // 上下哪边放得下放哪边；都放不下就在宽的一边收缩，绝不盖住输入框
      const box = menu.root.firstElementChild, w = 320, want = box.scrollHeight + 2
      const under = innerHeight - r.bottom - 14, over = r.top - 14
      const below = want <= under || under >= over, room = Math.max(120, below ? under : over)
      box.style.maxHeight = `${Math.min(520, room)}px`
      menu.move(Math.max(8, Math.min(r.left, innerWidth - w - 8)), below ? r.bottom + 6 : r.top - 6 - Math.min(want, 520, room))
    }
  }
  function close() { turn++; view = null; menu.hide() }
  function leave() { close(); badge.hide(); field = null }

  const foot = (...b) => h('div', { class: 'foot' }, ...b)
  const link = (name, text, fn) => h('button', { type: 'button', onclick: fn }, icon(name, 17), text)
  const openGen = () => show('gen')
  function body(...kids) { menu.show(h('div', { class: 'box', role: 'dialog', 'aria-label': 'Keys' }, ...kids)); place(); requestAnimationFrame(place) }

  /// auto：焦点进入时自动弹出；没有东西可给就保持安静
  async function show(what, auto = false) {
    const at = field, mine = ++turn
    if (!at) return
    view = what
    if (what === 'gen') {
      return body(h('div', { class: 'pad' }, generator({
        ask: recipe => send('generate', { recipe }).catch(e => { if (auto && mine === turn) close(); throw e }),
        actions: get => [h('button', { type: 'button', class: 'big brass', onclick: () => { if (!get()) return; const p = get(); close(); fillNew(p, at) } }, '使用这个密码')],
      })))
    }
    let list
    try { list = await send('match') } catch (e) {
      if (mine !== turn || auto) { if (mine === turn) view = null; return }
      if (e.code === 'locked') return body(h('div', { class: 'pad acts' }, h('button', { type: 'button', class: 'big', onclick: () => unlock(() => show('login')) }, icon('lock', 18), '解锁 Keys')), foot(link('dice', '生成密码', openGen)))
      return body(h('div', { class: 'sub' }, e.code === 'unpaired' ? '点工具栏上的 Keys 图标完成连接' : e.msg))
    }
    if (mine !== turn || field !== at) return
    const otp = kind(at) === 'otp'
    list = list.filter(i => otp ? i.otp : i.kind !== 'otp')
    let keys = []
    if (waiting && !otp) try { keys = await send('passkey_list', { rp_id: waiting.q.rp_id, allowed: waiting.q.allowed }) } catch { /* 网站的请求不合规，只给密码 */ }
    if (mine !== turn || field !== at) return
    if (!list.length && !keys.length && auto) { view = null; return }
    body(...keys.map(k => h('button', { type: 'button', class: 'row', onclick: () => usePasskey(k, at) }, tile(waiting?.q.rp_id || ''), h('span', { class: 't' }, h('b', {}, k.user_display || k.user_name || '通行密钥'), h('small', {}, ['通行密钥', k.user_name].filter(Boolean).join(' · '))))),
      ...(list.length || keys.length ? list.map(i => h('button', { type: 'button', class: 'row', onclick: () => use(i, at) }, tile(i.title), h('span', { class: 't' }, h('b', {}, i.title), h('small', {}, otp ? '填入验证码' : i.subtitle || '没有用户名')))) : [h('div', { class: 'sub' }, '没有这个网站的登录')]),
      foot(!otp && at.type === 'password' && link('dice', '生成密码', openGen), link('key', '打开 Keys', () => { close(); send('popup').catch(() => {}) })))
  }
  async function use(i, at) {
    close()
    try { fillLogin(await send('fill', { item: i.id }), at) } catch (e) { field = at; body(h('div', { class: 'sub' }, e.msg)) }
  }
  async function usePasskey(k, at) {
    const w = waiting
    close()
    if (!w) return
    try {
      const ok = await send('passkey_get', { rp_id: w.q.rp_id, credential_id: k.credential_id, challenge: w.q.challenge })
      if (waiting === w) { waiting = null; window.postMessage({ keys: 'answer', id: w.id, ok }, w.to) }
    } catch (e) { if (e.code !== 'denied') { field = at; body(h('div', { class: 'sub' }, e.msg)) } }
  }
  /// 请主程序解锁，然后等它
  async function unlock(then) {
    try {
      await send('unlock')
      for (let i = 0; i < 90; i++) {
        if ((await send('status')).state === 'unlocked') return then()
        await new Promise(r => setTimeout(r, 1000))
      }
    } catch { /* 主程序退出了，保持原样 */ }
  }

  addEventListener('focusin', e => {
    const t = e.composedPath()[0], k = t instanceof HTMLInputElement && kind(t)
    if (!k) { if (t !== badge.host && t !== menu.host) leave(); return }
    if (t === field && view) return
    close()
    field = t
    badge.show(h('button', { type: 'button', class: 'badge', 'aria-label': 'Keys', tabindex: '-1', onclick: () => view ? close() : show(k === 'new' ? 'gen' : 'login') }, icon('key', 18)))
    place()
    if (!t.value && !filling) show(k === 'new' ? 'gen' : 'login', true)
  }, true)
  addEventListener('focusout', () => setTimeout(() => { if (field && document.activeElement !== field && document.activeElement !== menu.host && document.activeElement !== badge.host) leave() }, 120), true)
  addEventListener('pointerdown', e => { const p = e.composedPath(); if (view && !p.includes(menu.host) && !p.includes(badge.host) && p[0] !== field) close() }, true)
  addEventListener('keydown', e => {
    if (!view || !e.isTrusted) return
    if (e.key === 'Escape') { close(); e.stopPropagation() }
    if (e.key === 'ArrowDown' && menu.on) { menu.root.querySelector('button')?.focus(); e.preventDefault() }
  }, true)
  addEventListener('input', e => { if (e.isTrusted && e.composedPath()[0] === field && view) close() }, true)
  addEventListener('scroll', () => field && place(), { capture: true, passive: true })
  addEventListener('resize', () => field && place(), { passive: true })

  // MARK: 记住刚提交的登录，提示保存
  function remember(s) {
    const all = secrets(s).filter(e => e.value)
    if (!all.length) return false
    const p = all.find(e => kind(e) === 'new') || all[0]
    send('remember', { username: userOf(s)?.value || '', password: p.value }).catch(() => {})
    return true
  }
  const submitted = s => { if (remember(s)) setTimeout(offer, 1500) }
  addEventListener('submit', e => { if (e.target instanceof HTMLFormElement) submitted(e.target) }, true)
  addEventListener('click', e => {
    if (!e.isTrusted) return
    const b = e.composedPath().find(x => x instanceof HTMLElement && (x.matches('button,[role=button],input[type=submit]')))
    if (b && b !== badge.host && b !== menu.host && !b.closest('form')) { const s = scope(b); if (s.querySelector?.('input[type=password]')) submitted(s) }
  }, true)
  addEventListener('keydown', e => { const t = e.composedPath()[0]; if (e.isTrusted && e.key === 'Enter' && t instanceof HTMLInputElement && t.type === 'password' && !t.form) submitted(scope(t)) }, true)

  async function offer() {
    if (!top || bar.on) return
    let p
    try { p = await send('pending') } catch { return }
    if (!p) return
    const done = () => bar.hide(), err = h('div', { class: 'err', role: 'alert' })
    const go = h('button', { type: 'button', class: 'big brass', onclick: async () => {
      go.disabled = true
      try { await send('save'); done() } catch (e) { err.textContent = e.msg; go.disabled = false }
    } }, p.action === 'update' ? '更新密码' : '保存')
    dialog(p.action === 'update' ? `更新「${p.title}」？` : '保存这个登录？', [p.username, p.host].filter(Boolean).join(' · '), err, h('div', { class: 'acts' }, h('button', { type: 'button', class: 'big quiet', onclick: () => { send('dismiss').catch(() => {}); done() } }, '不用了'), go))
    bar.onescape = done
  }
  function dialog(title, sub, ...kids) {
    bar.show(h('div', { class: 'box', role: 'dialog', 'aria-label': title }, h('div', { class: 'pad' }, h('div', { class: 'head' }, h('span', { class: 'logo' }, icon('key', 24)), h('div', {}, h('b', {}, title), h('span', {}, sub))), ...kids)))
    bar.move(Math.max(8, innerWidth - 336), 16)
  }
  if (top) document.readyState === 'complete' ? offer() : addEventListener('load', () => setTimeout(offer, 400))

  // MARK: 弹窗、右键菜单与快捷键
  chrome.runtime.onMessage.addListener((m, s, reply) => {
    if (s.id !== chrome.runtime.id) return
    if (m.type === 'generate') {
      const t = document.activeElement
      if (!document.hasFocus() || !usable(t) || (t.type !== 'password' && !TEXT.has(t.type))) return
      field = t; show('gen')
      return
    }
    if (m.origin !== location.origin) return reply({ filled: false }) // 页面已经换了
    if (m.type === 'fill') reply({ filled: m.data.kind === 'login' ? fillLogin(m.data) : fillFields(m.data.kind, m.data.fields) })
    if (m.type === 'insert') {
      const t = document.activeElement
      reply({ filled: fillNew(m.password) || (usable(t) && t.type === 'password' && fillNew(m.password, t)) })
    }
  })

  // MARK: 通行密钥。webauthn.js 在网页环境里拦截调用，这里决定是否接手并征求用户意见
  addEventListener('message', async e => {
    const m = e.data
    if (e.source !== window || typeof m?.id !== 'string') return
    if (m.keys === 'drop' && waiting?.id === m.id) waiting = null
    if (m.keys !== 'ask') return
    const to = location.origin === 'null' ? '*' : location.origin
    window.postMessage({ keys: 'ack', id: m.id }, to)
    if (m.op === 'offer') { if (top) waiting = { id: m.id, q: m.q, to }; return }
    let r
    try { r = await passkey(m) } catch (x) { r = x?.code === 'denied' || x?.code === 'excluded' ? { error: x.code } : { native: true } }
    window.postMessage({ keys: 'answer', id: m.id, ...r }, to)
  })
  async function ready() {
    try { return (await send('status')).state !== 'empty' } catch { return false }
  }
  async function passkey(m) {
    if (!top || bar.on || !(await ready())) return { native: true }
    const q = m.q, other = '其他方式'
    const pick = (title, sub, rows) => new Promise(done => {
      const end = v => { bar.hide(); done(v) }
      bar.onescape = () => end(null)
      dialog(title, sub, ...rows(end), h('div', { class: 'acts', style: 'margin-top:8px' }, h('button', { type: 'button', class: 'big quiet', onclick: () => end(null) }, other)))
    })
    if ((await send('status')).state !== 'unlocked') {
      const go = await new Promise(done => {
        bar.onescape = () => { bar.hide(); done(false) }
        dialog('使用通行密钥', location.host, h('div', { class: 'acts' }, h('button', { type: 'button', class: 'big quiet', onclick: () => { bar.hide(); done(false) } }, other), h('button', { type: 'button', class: 'big', onclick: () => unlock(() => { bar.hide(); done(true) }) }, '解锁 Keys')))
      })
      if (!go) return { native: true }
    }
    if (m.op === 'get') {
      const list = await send('passkey_list', { rp_id: q.rp_id, allowed: q.allowed })
      if (!list.length) return { native: true }
      const c = await pick('用通行密钥登录', q.rp_id, end => list.map(k => h('button', { type: 'button', class: 'row', onclick: () => end(k) }, tile(q.rp_id), h('span', { class: 't' }, h('b', {}, k.user_display || k.user_name || q.rp_id), h('small', {}, k.user_name)))))
      if (!c) return { native: true }
      return { ok: await send('passkey_get', { rp_id: q.rp_id, credential_id: c.credential_id, challenge: q.challenge }) }
    }
    const yes = await pick('创建通行密钥', [q.user_name, q.rp_id].filter(Boolean).join(' · '), end => [h('div', { class: 'acts' }, h('button', { type: 'button', class: 'big brass', onclick: () => end(true) }, '保存到 Keys'))])
    return yes ? { ok: await send('passkey_create', q) } : { native: true }
  }
})()
