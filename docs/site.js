(() => {
  const root = document.documentElement
  const all = (s, r = document) => [...r.querySelectorAll(s)]
  const one = (s, r = document) => r.querySelector(s)

  // the language that was chosen is kept for all the sites of Gamer Centre
  for (const a of all('.lang a')) a.addEventListener('click', () => { try { localStorage.setItem('gc-lang', a.hreflang) } catch {} })

  // on a phone an installer for Windows is of no use: the link goes to the computer instead
  const ua = navigator.userAgent
  const phone = /Android|iPhone|iPad|iPod/.test(ua) || (/Mac/.test(ua) && navigator.maxTouchPoints > 1)
  if (phone) {
    root.classList.add('phone')
    for (const b of all('.get .pc')) one('span', b).textContent = b.dataset.phone
    for (const b of all('.share')) b.addEventListener('click', async () => {
      const link = location.href.split('#')[0]
      try {
        if (navigator.share) return await navigator.share({ title: document.title, url: link })
        await navigator.clipboard.writeText(link)
        one('span', b).textContent = b.dataset.done
      } catch {}
    })
  }

  // the stage: a switch below, the program above
  const stage = one('.stage'), app = document.body.dataset.app
  const seg = one('.seg'), buttons = all('.seg button'), stills = all('.view img[data-state], .tel img[data-state]'), cap = one('.cap span')
  let state = 0, act = null
  function show(n, by) {
    state = n
    buttons.forEach((b, i) => { b.setAttribute('aria-checked', i === n); b.tabIndex = i === n ? 0 : -1 })
    stills.forEach(i => {
      const on = +i.dataset.state === n
      if (on && i.dataset.src) { i.src = i.dataset.src; delete i.dataset.src }
      i.classList.toggle('on', on)
    })
    if (cap) cap.textContent = buttons[n].dataset.cap
    if (act && by) act(n)
  }
  buttons.forEach((b, i) => b.addEventListener('click', () => show(i, true)))
  seg?.addEventListener('keydown', e => {
    const by = { ArrowRight: 1, ArrowLeft: -1 }[e.key]
    if (!by) return
    e.preventDefault()
    const n = (state + by + buttons.length) % buttons.length
    buttons[n].focus({ preventScroll: true })
    show(n, true)
  })
  if (buttons.length) show(0)

  const nap = ms => new Promise(r => setTimeout(r, ms))
  /** The program itself, in a frame. Pictures stay where there is no room for it. */
  window.gcLive = async (src, { drive, ready, wide = 900 }) => {
    if (phone || innerWidth < wide) return
    const view = one('.view'), frame = document.createElement('iframe')
    frame.title = view.dataset.title
    frame.src = src
    view.append(frame)
    await new Promise(r => frame.addEventListener('load', r, { once: true }))
    const w = frame.contentWindow
    // in the program the wheel stops at the edge of a list; here it goes on and turns the page
    const free = w.document.createElement('style')
    free.textContent = '*{overscroll-behavior:auto!important}'
    w.document.head.append(free)
    // what the program brings into view, it brings inside its own window: the page around stays where it is
    const inside = el => {
      for (let n = el.parentElement; n; n = n.parentElement) {
        const y = w.getComputedStyle(n).overflowY
        if ((y !== 'auto' && y !== 'scroll') || n.scrollHeight <= n.clientHeight + 1) continue
        const a = el.getBoundingClientRect(), b = n.getBoundingClientRect()
        n.scrollTop += a.top < b.top ? a.top - b.top : a.bottom > b.bottom ? a.bottom - b.bottom : 0
        return
      }
    }
    const html = w.HTMLElement.prototype, focus = html.focus
    html.focus = function (o) { focus.call(this, { ...o, preventScroll: true }); if (!o?.preventScroll) inside(this) }
    w.Element.prototype.scrollIntoView = function () { inside(this) }
    for (let i = 0; i < 200 && !ready(w); i++) await nap(50)
    if (!ready(w)) return void frame.remove()
    let turn = 0
    act = async n => {
      const mine = ++turn, held = document.activeElement
      await drive(w, n, () => mine === turn)
      if (document.activeElement === frame && held && held !== frame) held.focus({ preventScroll: true })
    }
    if (state) await act(state)
    stage.classList.add('live')
    return w
  }
  window.gcTools = {
    nap, one, all, phone,
    key: (w, o) => (w.document.activeElement ?? w.document.body).dispatchEvent(new w.KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...o })),
  }
})()

/* STAQ: its window with a made-up computer, driven by its own keys */
{
  const { nap, key, all, one } = gcTools
  gcLive(`${GC.base}demo/?lang=${GC.lang}`, {
    ready: w => one('.files .row', w.document),
    async drive(w, n, still) {
      const d = w.document
      const row = end => all('.files .row', d).find(r => r.innerText.split('\n')[0].trim().endsWith(end))
      const pick = r => {
        if (!r) return
        const b = r.getBoundingClientRect()
        const at = { bubbles: true, cancelable: true, view: w, button: 0, pointerId: 1, pointerType: 'mouse', isPrimary: true, clientX: b.left + 70, clientY: b.top + b.height / 2 }
        r.dispatchEvent(new w.PointerEvent('pointerdown', { ...at, buttons: 1 }))
        w.dispatchEvent(new w.PointerEvent('pointerup', at))
      }
      for (let i = 0; i < 2; i++) { key(w, { key: 'Escape' }); await nap(40) }
      for (let i = 0; i < 3 && !row('.zip'); i++) { key(w, { key: 'Backspace' }); await nap(180) }
      await nap(120)
      if (!still()) return
      if (n === 1) { pick(row('.zip')); await nap(160); key(w, { key: 'Enter' }) }
      if (n === 2) { pick(row('.jpg')); await nap(160); key(w, { key: ' ', code: 'Space' }) }
      if (n === 3) { pick(all('.files .row', d)[0]); await nap(220); all('button', d).filter(b => b.classList.contains('primary')).at(-1)?.click() }
      await nap(160)
    },
  })
}
