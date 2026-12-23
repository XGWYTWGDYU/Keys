// 弹窗与网页内浮层共用的一点界面工具。全程不用 innerHTML，不给注入留机会。
var KeysUI = (() => {
  const TILES = ['#2F5DE0', '#C2410C', '#0F766E', '#9D2B6B', '#4D5B2A', '#5B3FC4', '#8A5A12', '#334155']
  const ICONS = {
    key: 'M12 2a6 6 0 0 0-2 11.66V21a1 1 0 0 0 1 1h2.4a1 1 0 0 0 1-1v-.9h1.7a.9.9 0 0 0 .9-.9v-1.4a.9.9 0 0 0-.9-.9h-1.7v-3.24A6 6 0 0 0 12 2Zm0 3.7a2 2 0 1 1 0 4 2 2 0 0 1 0-4Z',
    dice: 'M7 3h10a4 4 0 0 1 4 4v10a4 4 0 0 1-4 4H7a4 4 0 0 1-4-4V7a4 4 0 0 1 4-4Zm0 2a2 2 0 0 0-2 2v10a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V7a2 2 0 0 0-2-2H7Zm1.6 2.2a1.4 1.4 0 1 1 0 2.8 1.4 1.4 0 0 1 0-2.8Zm6.8 0a1.4 1.4 0 1 1 0 2.8 1.4 1.4 0 0 1 0-2.8ZM12 10.6a1.4 1.4 0 1 1 0 2.8 1.4 1.4 0 0 1 0-2.8ZM8.6 14a1.4 1.4 0 1 1 0 2.8 1.4 1.4 0 0 1 0-2.8Zm6.8 0a1.4 1.4 0 1 1 0 2.8 1.4 1.4 0 0 1 0-2.8Z',
    again: 'M12 4a8 8 0 0 1 6.9 4V5.2a1 1 0 1 1 2 0V11a1 1 0 0 1-1 1h-5.700a1 1 0 1 1 0-2h3.300A6 6 0 1 0 18 14a1 1 0 0 1 1.900.6A8 8 0 1 1 12 4Z',
    back: 'M15.700 4.300a1 1 0 0 1 0 1.400L9.400 12l6.300 6.300a1 1 0 0 1-1.400 1.400l-7-7a1 1 0 0 1 0-1.400l7-7a1 1 0 0 1 1.400 0Z',
    copy: 'M9 3h9a3 3 0 0 1 3 3v9a3 3 0 0 1-3 3h-1v-2h1a1 1 0 0 0 1-1V6a1 1 0 0 0-1-1H9a1 1 0 0 0-1 1v1H6V6a3 3 0 0 1 3-3ZM6 8h8a3 3 0 0 1 3 3v7a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3v-7a3 3 0 0 1 3-3Zm0 2a1 1 0 0 0-1 1v7a1 1 0 0 0 1 1h8a1 1 0 0 0 1-1v-7a1 1 0 0 0-1-1H6Z',
    eye: 'M12 5c5 0 8.500 4 9.800 6.500a1 1 0 0 1 0 1C20.500 15 17 19 12 19s-8.500-4-9.800-6.500a1 1 0 0 1 0-1C3.500 9 7 5 12 5Zm0 2c-3.700 0-6.500 2.900-7.700 5 1.200 2.100 4 5 7.700 5s6.500-2.900 7.700-5C18.500 9.900 15.700 7 12 7Zm0 2.200a2.800 2.800 0 1 1 0 5.600 2.800 2.800 0 0 1 0-5.600Z',
    lock: 'M12 2a5 5 0 0 1 5 5v2.100A3 3 0 0 1 19 12v7a3 3 0 0 1-3 3H8a3 3 0 0 1-3-3v-7a3 3 0 0 1 2-2.900V7a5 5 0 0 1 5-5Zm0 2a3 3 0 0 0-3 3v2h6V7a3 3 0 0 0-3-3Z',
    card: 'M5 4h14a3 3 0 0 1 3 3v10a3 3 0 0 1-3 3H5a3 3 0 0 1-3-3V7a3 3 0 0 1 3-3Zm-1 6v7a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-7H4Zm0-2h16V7a1 1 0 0 0-1-1H5a1 1 0 0 0-1 1v1Z',
    note: 'M6 3h12a3 3 0 0 1 3 3v12a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3V6a3 3 0 0 1 3-3Zm1.500 5a1 1 0 0 0 0 2h9a1 1 0 1 0 0-2h-9Zm0 5a1 1 0 0 0 0 2h5a1 1 0 1 0 0-2h-5Z',
    person: 'M12 3a4.500 4.500 0 1 1 0 9 4.500 4.500 0 0 1 0-9Zm0 11c4.700 0 8 2.400 8 5.300 0 1-.8 1.700-1.800 1.700H5.800c-1 0-1.800-.7-1.800-1.700C4 16.400 7.300 14 12 14Z',
    close: 'M5.300 5.300a1 1 0 0 1 1.400 0L12 10.600l5.300-5.300a1 1 0 1 1 1.400 1.400L13.400 12l5.300 5.300a1 1 0 0 1-1.400 1.400L12 13.400l-5.300 5.300a1 1 0 0 1-1.400-1.400l5.300-5.300-5.300-5.300a1 1 0 0 1 0-1.400Z',
  }
  function h(tag, props, ...kids) {
    const e = document.createElement(tag)
    for (const [k, v] of Object.entries(props || {})) {
      if (v == null || v === false) continue
      if (k.startsWith('on')) e.addEventListener(k.slice(2), v)
      else if (k === 'class') e.className = v
      else if (k in e && typeof v !== 'string') e[k] = v
      else e.setAttribute(k, v)
    }
    e.append(...kids.flat().filter(x => x != null && x !== false))
    return e
  }
  function icon(name, size = 20) {
    const ns = 'http://www.w3.org/2000/svg', s = document.createElementNS(ns, 'svg'), p = document.createElementNS(ns, 'path')
    s.setAttribute('viewBox', '0 0 24 24'); s.setAttribute('width', size); s.setAttribute('height', size); s.setAttribute('aria-hidden', 'true')
    p.setAttribute('d', ICONS[name]); p.setAttribute('fill', 'currentColor'); p.setAttribute('fill-rule', 'evenodd')
    s.append(p)
    return s
  }
  const kindIcon = k => ({ card: 'card', bank: 'card', identity: 'person', passport: 'person', idcard: 'person', driver: 'person', note: 'note', document: 'note' })[k] || 'key'
  function tile(title, kind = 'login') {
    if (kind !== 'login') return h('span', { class: 'tile ink' }, icon(kindIcon(kind)))
    const n = [...title].reduce((a, c) => (Math.imul(a, 31) + c.codePointAt(0)) >>> 0, 7), e = h('span', { class: 'tile' }, ([...title][0] || '?').toUpperCase())
    e.style.background = TILES[n % TILES.length]
    return e
  }
  // 数字和符号换个颜色，方便辨认和抄写
  const colored = p => (p.match(/\p{L}+|\p{N}+|[^\p{L}\p{N}]+/gu) || []).map(t => h('span', { class: /\p{N}/u.test(t) ? 'num' : /\p{L}/u.test(t) ? '' : 'sym' }, t))

  /// 生成器面板。ask(recipe) 返回 {password, score}
  function generator({ ask, actions }) {
    const r = { mode: 'random', length: 20, digits: true, symbols: true, upper: true, words: 5 }
    const out = h('div', { class: 'pw', 'aria-live': 'polite' }), grade = h('span', { class: 'grade' }), opts = h('div', { class: 'opts' }), err = h('div', { class: 'err', role: 'alert' })
    let password = '', turn = 0
    const roll = async () => {
      const mine = ++turn
      try {
        const g = await ask({ ...r })
        if (mine !== turn) return
        password = g.password
        out.replaceChildren(...colored(password))
        const i = Math.max(0, Math.min(4, g.score))
        grade.textContent = ['很弱', '较弱', '一般', '不错', '很强'][i]
        grade.dataset.s = i
        err.textContent = ''
      } catch (e) { if (mine === turn) err.textContent = e.msg || '无法生成' }
    }
    const slider = (key, min, max, unit) => {
      const n = h('b', {}, String(r[key]))
      return h('label', { class: 'slide' }, unit, h('input', { type: 'range', min: String(min), max: String(max), value: String(r[key]), oninput: e => { r[key] = +e.target.value; n.textContent = r[key]; roll() } }), n)
    }
    const flip = (key, name) => h('button', { type: 'button', class: 'chip', 'aria-pressed': String(r[key]), onclick: e => { r[key] = !r[key]; e.currentTarget.setAttribute('aria-pressed', r[key]); roll() } }, name)
    const modes = [['random', '随机'], ['words', '单词'], ['pin', '数字']]
    const draw = () => {
      seg.replaceChildren(...modes.map(([m, n]) => h('button', { type: 'button', 'aria-pressed': String(r.mode === m), onclick: () => { r.mode = m; if (m === 'pin') r.length = 6; else if (r.length < 12) r.length = 20; draw(); roll() } }, n)))
      opts.replaceChildren(...(r.mode === 'random' ? [slider('length', 8, 64, '长度'), h('div', { class: 'chips' }, flip('upper', '大写'), flip('digits', '数字'), flip('symbols', '符号'))] : r.mode === 'words' ? [slider('words', 3, 10, '单词数')] : [slider('length', 4, 12, '位数')]))
    }
    const seg = h('div', { class: 'seg' })
    draw(); roll()
    return h('div', { class: 'gen' },
      h('div', { class: 'show' }, out, h('div', { class: 'under' }, grade, h('button', { type: 'button', class: 'ico', 'aria-label': '换一个', title: '换一个', onclick: roll }, icon('again')))),
      seg, opts, err, h('div', { class: 'acts' }, ...actions(() => password)))
  }
  const send = async (cmd, args) => {
    let r
    try { r = await chrome.runtime.sendMessage({ ...args, cmd }) } catch { throw { code: 'reload', msg: '扩展已更新，请刷新页面' } }
    if (!r) throw { code: 'reload', msg: '扩展没有响应，请刷新页面' }
    if (r.error) throw r.error
    return r.ok
  }
  const CSS = `
:host,:root{--bg:#fff;--card:#f3f3f4;--text:#0b0b0c;--sub:#6b6b70;--line:#e4e4e7;--brass:#ffcb2e;--bad:#d1342f;--good:#17814f;--blue:#2563eb;color-scheme:light}
@media(prefers-color-scheme:dark){:host,:root{--bg:#0b0b0c;--card:#19191b;--text:#f4f4f5;--sub:#9a9aa0;--line:#2c2c30;--bad:#ff6b62;--good:#4cc38a;--blue:#7aa7ff;color-scheme:dark}}
*{box-sizing:border-box}
button,input{font:inherit;color:inherit}
button{border:0;background:none;padding:0;cursor:pointer;touch-action:manipulation}
button:focus-visible,input:focus-visible{outline:2px solid var(--blue);outline-offset:2px}
button:disabled{opacity:.35;cursor:default}
.tile{flex:none;width:36px;height:36px;border-radius:11px;display:grid;place-items:center;color:#fff;font-weight:600;font-size:16px}
.tile.ink{background:var(--text);color:var(--bg)}
.row{width:100%;display:flex;align-items:center;gap:12px;text-align:left;padding:8px 10px;border-radius:14px;min-height:52px}
.row:hover,.row:focus-visible{background:var(--card)}
.row .t{flex:1;min-width:0}
.row .t>*{display:block;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.row b{font-weight:600}
.row small{font-size:13px;color:var(--sub)}
.big{display:flex;align-items:center;justify-content:center;gap:8px;min-height:44px;padding:0 16px;border-radius:14px;font-weight:600;background:var(--text);color:var(--bg);flex:1}
.big.brass{background:var(--brass);color:#0b0b0c}
.big.quiet{background:var(--card);color:var(--text)}
.big:active{opacity:.8}
.ico{width:36px;height:36px;border-radius:11px;display:grid;place-items:center;color:var(--sub);flex:none}
.ico:hover{background:var(--card);color:var(--text)}
.err{color:var(--bad);font-size:13px;font-weight:600}
.err:empty{display:none}
.gen{display:flex;flex-direction:column;gap:12px}
.show{background:var(--card);border-radius:18px;padding:16px 16px 8px}
.pw{font:600 19px/1.4 ui-monospace,Menlo,monospace;word-break:break-all;min-height:54px;user-select:all}
.num{color:var(--blue)}.sym{color:var(--bad)}
.under{display:flex;align-items:center;justify-content:space-between;margin-right:-8px}
.show .ico:hover{background:var(--line)}
.grade{font-size:13px;font-weight:600;color:var(--good)}
.grade[data-s="0"],.grade[data-s="1"],.grade[data-s="2"]{color:var(--bad)}
.seg{display:flex;background:var(--card);border-radius:12px;padding:3px}
.seg button{flex:1;min-height:32px;border-radius:9px;font-size:14px;font-weight:600;color:var(--sub)}
.seg button[aria-pressed=true]{background:var(--bg);color:var(--text)}
.opts{display:flex;flex-direction:column;gap:10px}
.slide{display:flex;align-items:center;gap:12px;font-size:14px;min-height:32px;white-space:nowrap}
.slide input{flex:1;accent-color:var(--text);min-width:0}
.slide b{min-width:22px;text-align:right;font-variant-numeric:tabular-nums}
.chips{display:flex;gap:8px}
.chip{flex:1;min-height:34px;border-radius:11px;font-size:14px;font-weight:600;background:var(--card);color:var(--sub)}
.chip[aria-pressed=true]{background:var(--text);color:var(--bg)}
.acts{display:flex;gap:8px}
`
  return { h, icon, tile, colored, generator, send, CSS }
})()
