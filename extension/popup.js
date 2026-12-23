(() => {
  const { h, icon, tile, colored, generator, send, CSS } = KeysUI
  const sheet = new CSSStyleSheet(); sheet.replaceSync(CSS)
  document.adoptedStyleSheets = [sheet]
  const app = document.getElementById('app')
  let tab = 'items', query = '', all = [], here = { origin: null, match: [] }, tick = null
  const draw = (...k) => { clearInterval(tick); app.replaceChildren(...k) }

  let gone
  function toast(t) {
    document.querySelector('.toast')?.remove()
    const e = h('div', { class: 'toast', role: 'status' }, t)
    document.body.append(e)
    clearTimeout(gone); gone = setTimeout(() => e.remove(), 1600)
  }
  const copy = async v => { try { await navigator.clipboard.writeText(v); toast('已拷贝') } catch { toast('无法拷贝') } }
  const middle = (title, text, ...k) => draw(h('div', { class: 'mid' }, h('span', { class: 'logo' }, icon('key', 40)), h('h1', {}, title), text && h('p', {}, text), ...k))

  async function start() {
    try {
      const s = await send('status')
      if (s.state === 'empty') return middle('还没有保险库', '请先在 Keys 里创建。')
      if (s.state !== 'unlocked') return locked()
      ;[all, here] = await Promise.all([send('list'), send('here')])
      home()
    } catch (e) { trouble(e) }
  }
  function trouble(e) {
    if (e.code === 'unpaired') return send('pairing').then(on => on ? code() : pair(), pair)
    if (e.code === 'locked') return locked()
    if (e.code === 'offline') return middle('打开 Keys', '先在这台 Mac 上打开 Keys。', h('button', { class: 'big', onclick: start }, '重试'))
    toast(e.msg)
  }
  function locked() {
    const b = h('button', { class: 'big', onclick: async () => {
      b.disabled = true
      try {
        await send('unlock')
        for (let i = 0; i < 90; i++) { if ((await send('status')).state === 'unlocked') return start(); await new Promise(r => setTimeout(r, 700)) }
      } catch (e) { return trouble(e) }
      b.disabled = false
    } }, icon('lock', 18), '解锁')
    middle('已锁定', '', b)
    b.focus()
  }
  function pair() {
    const go = h('button', { class: 'big', onclick: async () => { try { await send('pair_request'); code() } catch (e) { if (e.code === 'locked') toast('请先解锁 Keys'); else trouble(e) } } }, '连接')
    middle('连接 Keys', '', go)
  }
  function code() {
    const err = h('div', { class: 'err', role: 'alert' })
    const i = h('input', { class: 'code', inputmode: 'numeric', maxlength: '6', autocomplete: 'off', 'aria-label': '6 位连接码', oninput: async () => {
      i.value = i.value.replace(/\D/g, '')
      if (i.value.length < 6) return
      try { await send('pair_confirm', { code: i.value, name: 'Chrome' }); start() } catch (e) { err.textContent = e.msg; i.value = ''; if (e.code === 'pair_expired') { send('pair_reset').catch(() => {}); setTimeout(pair, 1400) } }
    } })
    middle('输入连接码', '输入 Keys 窗口里显示的 6 位数字。', i, err)
    i.focus()
  }

  const tabs = () => h('nav', { class: 'tabs' }, ...[['items', 'key', '条目'], ['gen', 'dice', '生成密码']].map(([k, ic, n]) => h('button', { 'aria-current': String(tab === k), onclick: () => { tab = k; home() } }, icon(ic, 18), n)))
  function row(i, fill) {
    return h('div', { class: 'line' }, h('button', { class: 'row', onclick: () => detail(i.id) }, tile(i.title, i.kind), h('span', { class: 't' }, h('b', {}, i.title), i.subtitle && h('small', {}, i.subtitle))), fill && h('button', { class: 'fillbtn', onclick: () => fillItem(i.id) }, '填充'))
  }
  async function fillItem(item) { try { await send('fill', { item }); window.close() } catch (e) { trouble(e) } }

  function home() {
    if (tab === 'gen') return gen()
    const list = h('div', { class: 'scroll' })
    const paint = () => {
      const q = query.trim().toLowerCase()
      if (q) {
        const hit = all.filter(i => `${i.title} ${i.subtitle} ${i.url || ''}`.toLowerCase().includes(q))
        return list.replaceChildren(...(hit.length ? hit.map(i => row(i)) : [h('div', { class: 'none' }, '没有结果')]))
      }
      const ids = new Set(here.match.map(i => i.id)), rest = all.filter(i => !ids.has(i.id))
      list.replaceChildren(...(here.match.length ? [h('h2', {}, new URL(here.origin).host), ...here.match.map(i => row(i, true)), h('h2', {}, '全部')] : []), ...rest.map(i => row(i)), ...(all.length ? [] : [h('div', { class: 'none' }, '还没有条目')]))
    }
    const s = h('input', { type: 'search', placeholder: '搜索', 'aria-label': '搜索', value: query, oninput: e => { query = e.target.value; paint() } })
    draw(h('div', { class: 'top' }, s, h('button', { class: 'ico', title: '锁定', 'aria-label': '锁定', onclick: async () => { try { await send('lock') } catch (e) { return trouble(e) } locked() } }, icon('lock'))), list, tabs())
    paint(); s.focus()
  }

  async function gen() {
    const past = h('div')
    const pane = generator({ ask: recipe => send('generate', { recipe }).catch(e => { if (['offline', 'unpaired', 'locked'].includes(e.code)) trouble(e); throw e }), actions: get => [
      h('button', { class: 'big quiet', onclick: async () => { await send('keep', { password: get() }); copy(get()); recent() } }, icon('copy', 18), '拷贝'),
      here.origin && h('button', { class: 'big brass', onclick: async () => { try { await send('insert', { password: get() }); window.close() } catch (e) { trouble(e) } } }, '填入网页'),
    ].filter(Boolean) })
    const recent = async () => {
      const l = await send('recent')
      past.replaceChildren(...(l.length ? [h('h2', {}, '最近生成'), h('div', { class: 'fields' }, ...l.map(r => h('div', { class: 'f' }, h('button', { class: 'v', title: '拷贝', onclick: () => copy(r.password) }, h('span', { class: 'mono' }, ...colored(r.password)), h('small', {}, new Date(r.at).toLocaleTimeString('zh-CN', { hour: '2-digit', minute: '2-digit' }))))))] : []))
    }
    draw(h('div', { class: 'top' }, h('h1', {}, '生成密码')), h('div', { class: 'scroll' }, h('div', { style: 'padding:0 4px' }, pane), past), tabs())
    recent().catch(() => {})
  }

  async function detail(id) {
    let i
    try { i = await send('item', { item: id }) } catch (e) { return trouble(e) }
    const line = f => {
      if (f.kind === 'otp') return otp(id, f, i.code)
      const secret = f.kind === 'secret'
      const v = h('span', { class: secret || f.kind === 'number' ? 'mono' : '' }, secret ? '••••••••••' : f.value)
      let shown = false
      return h('div', { class: 'f' }, h('button', { class: 'v', title: '拷贝', onclick: () => copy(f.value) }, h('small', {}, f.label), v),
        secret && h('button', { class: 'ico', 'aria-label': `显示${f.label}`, 'aria-pressed': 'false', onclick: e => { shown = !shown; e.currentTarget.setAttribute('aria-pressed', shown); v.replaceChildren(...(shown ? colored(f.value) : ['••••••••••'])) } }, icon('eye')))
    }
    const fields = i.fields.filter(f => f.value)
    const web = here.origin && (here.match.some(m => m.id === id) || ['card', 'identity'].includes(i.kind) || (['login', 'password', 'otp'].includes(i.kind) && !i.urls?.length))
    draw(h('div', { class: 'top' }, h('button', { class: 'ico', 'aria-label': '返回', onclick: home }, icon('back')), h('h1', {}, '')),
      h('div', { class: 'scroll' },
        h('div', { class: 'name' }, tile(i.name || i.title, i.kind), h('div', {}, h('b', {}, i.name || i.title), i.urls?.[0] && h('small', {}, i.urls[0].replace(/^https?:\/\//, '')))),
        fields.length > 0 && h('div', { class: 'fields' }, ...fields.map(line)),
        i.passkeys?.length > 0 && h('div', { class: 'fields' }, ...i.passkeys.map(p => h('div', { class: 'f' }, h('div', { class: 'v' }, h('small', {}, '通行密钥'), h('span', {}, p.user_name || p.rp_id))))),
        i.notes && h('div', { class: 'fields' }, h('div', { class: 'f' }, h('div', { class: 'v' }, h('small', {}, '备注'), h('span', { style: 'white-space:pre-wrap' }, i.notes)))),
        web && h('div', { class: 'acts', style: 'padding:0 4px' }, h('button', { class: 'big brass', onclick: () => fillItem(id) }, '填入当前网页'))))
  }
  function otp(id, f, code) {
    const v = h('span', { class: 'otp' }), left = h('span', { class: 'left' })
    const paint = () => {
      const n = code.period - Math.floor(Date.now() / 1000) % code.period
      v.textContent = code.code.replace(/^(\d{3})(\d{3})$/, '$1 $2')
      left.textContent = `${n} 秒`
      if (n === code.period) send('item', { item: id }).then(i => { code = i.code || code; v.textContent = code.code.replace(/^(\d{3})(\d{3})$/, '$1 $2') }).catch(trouble)
    }
    if (!code) return h('div', { class: 'f' }, h('div', { class: 'v' }, h('small', {}, f.label), h('span', {}, '密钥无效')))
    paint(); setTimeout(() => { tick = setInterval(paint, 1000) })
    return h('div', { class: 'f' }, h('button', { class: 'v', title: '拷贝', onclick: () => copy(code.code) }, h('small', {}, f.label), v), left)
  }
  start()
})()
