import { pageChannel } from '../../kick/route.js'
import { T } from '../../strings.js'

// The kick.com side: the button in kick.com's top bar (or a corner one), the "Encrypted message"
// buttons on profiles and user cards, and the frames the panel and the chat windows live in. Those
// frames are extension pages, so kick.com's scripts can't read them or what is typed there (keys and
// passwords included). This script only places them; it talks to them and to the engine through the
// service worker's port, never through the page.
//
// Runs as the messenger feature: everything it adds to kick.com goes when the feature stops.

export default function messenger(ctx) {
  const UI = chrome.runtime.getURL('ui.html')
  const HEX64 = /^[0-9a-f]{64}$/
  const newToken = () => Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, '0')).join('')

  let port = null
  let seq = 0
  const waiting = new Map()
  /** What the worker tells this script: the count, and whose channel is one's own. */
  let info = { n: 0, reqs: 0, linked: false, me: '' }
  /** The panel's frame (made the first time it opens). */
  let panel = null
  /** Set when the feature stops: nothing reconnects or redraws after that. */
  let stopped = false

  function connect() {
    if (stopped || !chrome.runtime?.id) return false // stopped, or the extension was reloaded: this copy is done
    try {
      port = chrome.runtime.connect({ name: 'kcm-tab' })
    } catch {
      port = null
      return false
    }
    port.onMessage.addListener(onPortMessage)
    port.onDisconnect.addListener(() => {
      port = null
      // The worker restarted: back in, and it learns the frames again.
      setTimeout(() => {
        if (port || !connect()) return
        for (const f of frames()) register(f)
        lastShown = ''
        reportShown()
        ask('state').then(setInfo)
      }, 400)
    })
    return true
  }
  function post(msg) {
    if (!port && !connect()) return false
    try {
      port.postMessage(msg)
      return true
    } catch {
      port = null
      return false
    }
  }
  function ask(type, args = {}) {
    const id = ++seq
    return new Promise((resolve) => {
      waiting.set(id, resolve)
      if (!post({ id, type, ...args })) {
        waiting.delete(id)
        resolve({})
      }
    })
  }

  function onPortMessage(m) {
    if (!m || typeof m !== 'object') return
    if (m.type === 'reply') {
      const w = waiting.get(m.id)
      if (w) {
        waiting.delete(m.id)
        w(m.reply || {})
      }
    } else if (m.type === 'badge') setInfo(m)
    else if (m.type === 'fromUi') onFrameMessage(m.token, m.msg || {})
    else if (m.type === 'pageFetch') pageFetch(m.id, m.url)
  }

  function setInfo(m) {
    if (!m || typeof m.n !== 'number') return
    info = { n: m.n, reqs: m.reqs || 0, linked: !!m.linked, me: String(m.me || '').toLowerCase() }
    const count = info.n ? String(Math.min(info.n, 99)) : ''
    fab.querySelector('.count').textContent = count
    fab.classList.toggle('has', info.n > 0)
    navBtn.querySelector('.count').textContent = count
    navBtn.classList.toggle('has', info.n > 0)
    navBtn.title = info.reqs ? T.requestsWaiting(info.reqs) : T.title
  }

  // ---- kick.com's own fetch, for pictures and emotes only (the worker never trusts it for more)

  const FETCHABLE = /^\/(api\/v2\/channels\/[a-z0-9_-]{1,40}|emotes\/[A-Za-z0-9_-]{1,40})$/
  /** Through main.js (page world, where kick.com's bot check signs requests). */
  function pageWorldFetch(url) {
    return new Promise((resolve) => {
      const id = 'kcm' + newToken()
      const on = (e) => {
        if (e.source !== window || !e.data || e.data.kcmReply !== id) return
        window.removeEventListener('message', on)
        resolve(e.data.body ?? null)
      }
      window.addEventListener('message', on)
      window.postMessage({ kcmFetch: id, url }, location.origin)
      setTimeout(() => {
        window.removeEventListener('message', on)
        resolve(null)
      }, 8000)
    })
  }
  async function pageFetch(id, url) {
    let body = null
    if (typeof url === 'string' && FETCHABLE.test(url)) {
      try {
        const r = await fetch(url, { credentials: 'include', headers: { Accept: 'application/json' } })
        if (r.ok) body = await r.json()
      } catch {}
      if (body == null) body = await pageWorldFetch(url)
    }
    post({ type: 'pageFetchReply', id, body })
  }

  // ---- the buttons and the frames, in a closed shadow root so the site's styles and ours never mix

  const host = document.createElement('div')
  host.id = 'kciktv-messenger'
  const root = host.attachShadow({ mode: 'closed' })
  root.innerHTML = `<style>${CSS()}</style>
  <button class="fab" title="${T.title}"><svg viewBox="0 0 24 24"><path d="M7 10V7a5 5 0 0 1 10 0v3"/><rect x="4.5" y="10" width="15" height="11" rx="3"/></svg><span class="count"></span></button>`
  const fab = root.querySelector('.fab')
  ;(document.body || document.documentElement).appendChild(host)

  fab.addEventListener('click', (e) => e.isTrusted && toggle())

  // Docked in kick.com's own top bar, by the Kicks balance, as one of its buttons; the corner button
  // only stays where that bar isn't (signed out, or the site changed).
  const navHost = document.createElement('span')
  navHost.id = 'kciktv-messenger-nav'
  navHost.style.cssText = 'display:inline-flex;align-items:center;flex:none;'
  const navRoot = navHost.attachShadow({ mode: 'closed' })
  navRoot.innerHTML = `<style>${NAV_CSS()}</style><button class="nav" title="${T.title}" aria-label="${T.title}"><svg viewBox="0 0 24 24"><path d="M5 5.5h14a1.5 1.5 0 0 1 1.5 1.5v9a1.5 1.5 0 0 1-1.5 1.5H10l-4.5 3.5V17.5H5A1.5 1.5 0 0 1 3.5 16V7A1.5 1.5 0 0 1 5 5.5z"/><path d="M9.5 11.5v-1a2.5 2.5 0 0 1 5 0v1"/><rect x="8.5" y="11.5" width="7" height="4" rx="1"/></svg><span class="count"></span></button>`
  const navBtn = navRoot.querySelector('.nav')
  navBtn.addEventListener('click', (e) => {
    e.stopPropagation()
    if (e.isTrusted) toggle()
  })
  const ANCHOR = '[data-testid="kicks-top-nav"]'
  function dock() {
    if (stopped) return
    const anchor = document.querySelector(ANCHOR)
    if (anchor && anchor.parentElement) {
      if (!navHost.isConnected || navHost.nextElementSibling !== anchor) anchor.parentElement.insertBefore(navHost, anchor)
    } else if (navHost.isConnected) {
      navHost.remove()
    }
    fab.hidden = navHost.isConnected
    place()
  }
  /** The panel hangs under its button when docked, else above the corner one. */
  function place() {
    if (!panel) return
    const s = panel.el.style
    panel.el.classList.toggle('docked', navHost.isConnected)
    if (!navHost.isConnected) {
      s.top = s.right = ''
      return
    }
    const r = navBtn.getBoundingClientRect()
    s.top = `${Math.round(r.bottom + 10)}px`
    s.right = `${Math.max(8, Math.round(innerWidth - r.right - 6))}px`
  }
  let dockQueued = false
  const dockWatch = new MutationObserver(() => {
    // The site redraws its bar now and then: back in, once a frame at most.
    if (dockQueued || (navHost.isConnected && navHost.nextElementSibling?.matches?.(ANCHOR))) return
    dockQueued = true
    requestAnimationFrame(() => {
      dockQueued = false
      dock()
    })
  })
  dockWatch.observe(document.documentElement, { childList: true, subtree: true })
  ctx.onCleanup(() => dockWatch.disconnect())
  ctx.on(window, 'resize', place)
  dock()

  /** Frames by token: the panel's and the windows'. */
  const byToken = new Map()
  const frames = () => byToken.values()

  function register(f) {
    post({ type: 'frame', token: f.token, init: f.init })
  }
  function toUi(f, msg) {
    post({ type: 'toUi', token: f.token, msg })
  }

  /** An extension page in a frame (`init` tells it what it is, through the worker, not the address). */
  function makeFrame(kind, init, onLost) {
    const f = { token: newToken(), init, loads: 0, onLost }
    f.el = document.createElement('iframe')
    f.el.className = 'frame ' + kind
    f.el.title = T.title
    f.el.setAttribute('allow', 'clipboard-write')
    f.el.addEventListener('load', () => {
      // Loaded again: something navigated it (the page can reach frames), so it isn't ours now.
      if (++f.loads > 1) onLost()
    })
    byToken.set(f.token, f)
    register(f)
    f.el.src = UI + '#t=' + f.token
    return f
  }
  function dropFrame(f) {
    f.el.remove()
    byToken.delete(f.token)
    post({ type: 'unframe', token: f.token })
  }

  // ---- the panel

  function panelFrame() {
    if (panel) return panel
    const f = makeFrame('panel', { role: 'panel' }, () => {
      dropFrame(f)
      if (panel === f) panel = null
      navBtn.classList.remove('on')
      reportShown()
    })
    f.el.hidden = true
    root.append(f.el)
    panel = f
    return f
  }
  const panelShown = () => !!panel && !panel.el.hidden
  function showPanel(cmd = {}) {
    const f = panelFrame()
    f.el.hidden = false
    navBtn.classList.add('on')
    place()
    toUi(f, { op: 'show', channel: pageChannel(), ...cmd })
    reportShown()
  }
  function hidePanel() {
    if (!panelShown()) return
    panel.el.hidden = true
    navBtn.classList.remove('on')
    toUi(panel, { op: 'hidden' })
    reportShown()
  }
  function toggle(force) {
    if (force ?? !panelShown()) showPanel()
    else hidePanel()
  }

  // ---- chat windows: one frame each on the bottom edge, left of kick.com's chat. The header slides
  // one; a double-click puts it back in the row. Open windows survive a tab reload.

  const wins = new Map() // peer identity (or 'name:x' while looking them up) → window
  let activeKey = null
  let zTop = 0
  const WIN_W = 328
  const MIN_W = 240
  const MIN_H = 43
  const Z_WIN = 2147483100

  /** Where the row ends on the right: left of kick.com's chat when it is there. */
  function edgeRight() {
    const ch = document.getElementById('channel-chatroom')
    const r = ch ? ch.getBoundingClientRect() : null
    return r && r.width > 0 && r.height > 0 && r.left > innerWidth / 2 && r.right >= innerWidth - 4 ? Math.round(innerWidth - r.left + 12) : 16
  }
  const winWidth = (w) => (w.min ? MIN_W : WIN_W)
  const clampX = (w, x) => Math.round(Math.min(Math.max(0, x), innerWidth - winWidth(w)))
  function sizeWin(w) {
    const s = w.frame.el.style
    s.width = winWidth(w) + 'px'
    s.height = (w.min ? (w.h >= 30 && w.h <= 90 ? w.h : MIN_H) : Math.max(200, Math.min(440, innerHeight - 120))) + 'px'
  }
  /** The row from the right, newest nearest the edge; slid ones stay where they were put. */
  function layoutWins() {
    let at = innerWidth - edgeRight()
    for (const w of [...wins.values()].reverse()) {
      if (w.x != null) continue
      at -= winWidth(w)
      w.frame.el.style.left = Math.max(0, at) + 'px'
      at -= 10
    }
    for (const w of wins.values()) if (w.x != null) w.frame.el.style.left = clampX(w, w.x) + 'px'
  }
  ctx.interval(() => wins.size && layoutWins(), 1500)
  ctx.on(window, 'resize', () => {
    for (const w of wins.values()) sizeWin(w)
    if (wins.size) layoutWins()
  })

  /** `read`: opened by the user (the chat counts as read and watched); else only once they act in it. */
  function makeWin(key, opts) {
    const cap = Math.max(1, Math.floor((innerWidth - edgeRight() - 16) / (WIN_W + 10)))
    const old = [...wins.values()].sort((a, b) => a.used - b.used)
    while (old.length >= cap) closeWin(old.shift())
    const w = { key, peer: opts.peer || null, name: opts.name || '', min: !!opts.min, x: Number.isFinite(opts.x) ? opts.x : null, used: Date.now(), armed: !!opts.read, h: 0 }
    w.frame = makeFrame('win', { role: 'win', peer: w.peer, name: w.name, min: w.min, read: w.armed, mode: opts.mode || null }, () => closeWin(w))
    w.frame.win = w
    wins.set(key, w)
    w.frame.el.style.zIndex = String(Z_WIN + ++zTop)
    sizeWin(w)
    root.append(w.frame.el)
    // Opened by the user: typing goes straight in.
    if (w.armed && !w.min) w.frame.el.addEventListener('load', () => w.frame.el.focus(), { once: true })
    activeKey = key
    layoutWins()
    saveWins()
    reportShown()
    return w
  }

  function focusWin(w) {
    w.used = Date.now()
    activeKey = w.key
    if (zTop > 400) {
      // Renumbered now and then, in the same order.
      zTop = 0
      for (const x of [...wins.values()].sort((a, b) => Number(a.frame.el.style.zIndex) - Number(b.frame.el.style.zIndex))) x.frame.el.style.zIndex = String(Z_WIN + ++zTop)
    }
    if (Number(w.frame.el.style.zIndex) !== Z_WIN + zTop) w.frame.el.style.zIndex = String(Z_WIN + ++zTop)
    reportShown()
  }

  function closeWin(w) {
    if (!w || wins.get(w.key) !== w) return
    dropFrame(w.frame)
    wins.delete(w.key)
    if (activeKey === w.key) activeKey = null
    layoutWins()
    saveWins()
    reportShown()
  }

  function reveal(w, opts = {}) {
    if (opts.read) w.armed = true
    focusWin(w)
    toUi(w.frame, { op: 'reveal', read: !!opts.read, mode: opts.mode || null })
    if (opts.read) w.frame.el.focus()
    reportShown()
  }

  function openChat(peer, opts = {}) {
    if (!HEX64.test(peer || '')) return
    const have = wins.get(peer)
    if (have) return reveal(have, opts)
    if (!opts.min) hidePanel()
    makeWin(peer, { ...opts, peer })
  }

  /** A word from a frame (through the worker). */
  function onFrameMessage(token, m) {
    const f = byToken.get(token)
    if (!f) return
    if (f === panel) {
      if (m.op === 'hide') hidePanel()
      else if (m.op === 'openChat') openChat(m.peer, { read: true, mode: m.mode === 'key' ? 'key' : null })
      else if (m.op === 'closeWin') closeWin(wins.get(m.peer))
      return
    }
    const w = f.win
    if (!w || wins.get(w.key) !== w) return
    switch (m.op) {
      case 'close':
        return closeWin(w)
      case 'focus':
        return focusWin(w)
      case 'armed':
        w.armed = true
        return reportShown()
      case 'min':
        w.min = !!m.min
        w.h = Number(m.h) || 0
        sizeWin(w)
        layoutWins()
        saveWins()
        return reportShown()
      case 'meta':
        if (m.peer === w.peer && typeof m.name === 'string') w.name = m.name
        return
      case 'rekey': {
        // Looked up by name: now it is their chat (or theirs was open already).
        if (w.peer || !HEX64.test(m.peer || '')) return
        const other = wins.get(m.peer)
        if (other) {
          closeWin(w)
          return reveal(other, { read: w.armed })
        }
        wins.delete(w.key)
        w.key = w.peer = m.peer
        w.frame.init = { ...w.frame.init, peer: m.peer }
        wins.set(w.key, w)
        activeKey = w.key
        toUi(w.frame, { op: 'attach', peer: m.peer })
        saveWins()
        return reportShown()
      }
      case 'drag':
        if (m.phase === 'start') {
          w.dragFrom = w.frame.el.getBoundingClientRect().left
          w.frame.el.classList.add('sliding')
        } else if (m.phase === 'move' && w.dragFrom != null && Number.isFinite(m.dx)) {
          w.x = clampX(w, w.dragFrom + m.dx)
          w.frame.el.style.left = w.x + 'px'
        } else if (m.phase === 'end') {
          w.frame.el.classList.remove('sliding')
          w.dragFrom = null
          if (m.moved) saveWins()
        }
        return
      case 'home':
        if (w.x == null) return
        w.x = null
        layoutWins()
        return saveWins()
    }
  }

  function saveWins() {
    const list = [...wins.values()].filter((w) => w.peer).map((w) => ({ peer: w.peer, min: w.min, x: w.x }))
    ask('wins', { set: list })
  }
  async function restoreWins() {
    const s = await ask('state')
    setInfo(s)
    if (!info.linked) return
    const r = await ask('wins')
    for (const x of (r && r.list) || []) {
      // Back as they were, but not read (nor watched) until the user acts in them.
      if (!wins.has(x.peer)) openChat(x.peer, { min: !!x.min, x: Number.isFinite(x.x) ? x.x : null, read: false })
    }
  }

  /** On screen (the panel or a window the user is in, in a visible tab) and which chat: presence follows it. */
  let lastShown = ''
  function reportShown() {
    const open = [...wins.values()].filter((w) => w.peer && !w.min && w.armed)
    const on = document.visibilityState === 'visible' && (panelShown() || open.length > 0)
    const act = wins.get(activeKey)
    const peer = !on ? '' : act && act.peer && !act.min && act.armed ? act.peer : open.length ? open[open.length - 1].peer : ''
    const key = on + ':' + peer
    if (key === lastShown) return
    lastShown = key
    ask('shown', { on, peer })
  }
  ctx.on(document, 'visibilitychange', reportShown)

  const onRuntimeMessage = (m) => {
    if (!m || typeof m !== 'object') return
    if (m.type === 'toggle') toggle()
    // A notification the user clicked: their chat.
    if (m.type === 'openChat') openChat(m.peer, { read: true })
    // A message request's notification: the list (requests on top).
    if (m.type === 'openList') showPanel({ list: true })
  }
  chrome.runtime.onMessage.addListener(onRuntimeMessage)

  // ---- "Encrypted message" buttons by a channel's Follow button and on the chat's user card

  const POPUP = '[data-radix-popper-content-wrapper], [role="dialog"], #user-identity'
  const NAME_RE = /^[A-Za-z0-9_]{2,25}$/
  const MSG_PATH = 'M5 3h10a3 3 0 0 1 3 3v6a3 3 0 0 1-3 3H9.6l-3.9 2.9A.75.75 0 0 1 4.5 17.3V15A3 3 0 0 1 2 12V6a3 3 0 0 1 3-3zm1.25 5.25a1 1 0 1 0 0 2 1 1 0 0 0 0-2zm3.75 0a1 1 0 1 0 0 2 1 1 0 0 0 0-2zm3.75 0a1 1 0 1 0 0 2 1 1 0 0 0 0-2z'
  /** Uses kick.com's own data attributes so the site styles it like the bell and heart beside it. */
  function secureButton(name, iconOnly, size = 'md') {
    const b = document.createElement('button')
    b.type = 'button'
    b.className = 'kciktv-secure-btn'
    Object.assign(b.dataset, { scope: 'button', part: 'root', slot: 'button', variant: 'default', size, kcmFor: name.toLowerCase() })
    if (iconOnly) b.dataset.iconOnly = 'true'
    else b.style.width = '100%'
    b.setAttribute('aria-label', T.sendSecure)
    b.title = T.sendSecure
    b.innerHTML = `<span data-scope="button" data-part="adornment" data-slot="button-adornment" aria-hidden="true"><svg width="20" height="20" viewBox="0 0 20 20" xmlns="http://www.w3.org/2000/svg" fill="none" class="inline-block shrink-0"><path fill="currentColor" fill-rule="evenodd" d="${MSG_PATH}"/></svg></span>${iconOnly ? '' : '<span data-scope="button" data-part="label" data-slot="button-label"></span>'}`
    if (!iconOnly) b.querySelector('[data-part="label"]').textContent = T.sendSecure
    b.addEventListener('click', (e) => {
      e.preventDefault()
      e.stopPropagation()
      // Only a real click: page scripts can't open (and look up) chats with it.
      if (e.isTrusted) messageUser(name)
    })
    return b
  }

  /** The channel page: first in the bar with its Follow button (not on one's own channel). */
  function profileButton() {
    const slug = pageChannel()
    for (const old of document.querySelectorAll('.kciktv-secure-btn')) {
      if (!old.closest(POPUP) && old.dataset.kcmFor !== (slug || '').toLowerCase() && !old.dataset.kcmCard) old.remove()
    }
    if (!slug || slug.toLowerCase().replace(/-/g, '_') === info.me) return
    for (const f of document.querySelectorAll('[data-testid="follow-button"]')) {
      if (f.closest(POPUP) || f.closest('[data-kcm-card]')) continue
      // The heart sits in a `display: contents` wrapper inside the bar (bell, heart, gift, sub).
      const at = f.parentElement && f.parentElement.classList.contains('contents') ? f.parentElement : f
      const bar = at.parentElement
      if (!bar) return
      const first = bar.firstElementChild
      if (first && first.classList.contains('kciktv-secure-btn') && first.dataset.kcmFor === slug.toLowerCase()) return
      for (const b of bar.querySelectorAll(':scope > .kciktv-secure-btn')) b.remove()
      bar.prepend(secureButton(slug, true))
      return
    }
  }

  // The chat's user card (kick.com's #user-identity, which a name in the chat opens): the button goes
  // after the card's heart, in the row with "gift a sub", for the user the card shows.
  function cardButton() {
    const card = document.getElementById('user-identity')
    if (!card) return
    const link = card.querySelector('a[title][href*="kick.com/"]')
    const name = link ? link.title.trim() : ''
    const have = card.querySelector('.kciktv-secure-btn')
    if (!NAME_RE.test(name) || name.toLowerCase() === info.me) {
      if (have) have.remove()
      return
    }
    if (have) {
      if (have.dataset.kcmFor === name.toLowerCase()) return
      have.remove()
    }
    const row = [...card.querySelectorAll('div.flex-wrap')].find((d) => d.querySelector(':scope > button[data-scope="button"]'))
    if (!row) return
    const btn = secureButton(name, true, 'sm')
    btn.dataset.kcmCard = '1'
    const heart = row.querySelector(':scope > button[data-icon-only="true"]')
    if (heart) heart.after(btn)
    else row.prepend(btn)
  }

  /** The profile and user card buttons follow their setting (live: open chats stay as they are). */
  let buttonTimers = []
  function applyButtons(values) {
    const on = values.profileButtons !== false
    if (on && !buttonTimers.length) buttonTimers = [setInterval(profileButton, 1200), setInterval(cardButton, 400)]
    else if (!on && buttonTimers.length) {
      for (const t of buttonTimers) clearInterval(t)
      buttonTimers = []
      for (const b of document.querySelectorAll('.kciktv-secure-btn')) b.remove()
    }
  }
  applyButtons(ctx.settings())
  ctx.onSettings(applyButtons)

  /** "Encrypted message" on a profile or a chat user card: straight to their window. */
  async function messageUser(slug) {
    if (!/^[A-Za-z0-9_-]{2,30}$/.test(slug || '')) return
    // Channel addresses write a name's underscores as dashes.
    const name = slug.replace(/-/g, '_')
    const r = await ask('peerByName', { name })
    if (!r.linked) {
      // Not set up here yet: the panel (it looks them up once linked).
      return showPanel({ autoStart: name })
    }
    const lower = name.toLowerCase()
    for (const w of wins.values()) if ((w.name || '').toLowerCase() === lower) return reveal(w, { read: true })
    if (r.peer) return openChat(r.peer, { read: true })
    hidePanel()
    // Looked up in its own window ("looking up…"), which turns into their chat.
    makeWin('name:' + lower, { name, read: true })
  }

  // A notification opened kick.com for a conversation, or the toolbar button asked for the panel.
  const hash = location.hash
  // Done with it: a reload doesn't ask again.
  if (hash.startsWith('#kciktv-')) history.replaceState(history.state, '', location.pathname + location.search)
  connect()
  restoreWins().then(async () => {
    if (hash.startsWith('#kciktv-chat=')) {
      // Anyone can link here: only an existing chat opens, and it isn't read until the user acts in it.
      const peer = decodeURIComponent(hash.slice('#kciktv-chat='.length))
      if (HEX64.test(peer) && (await ask('hasChat', { peer })).ok) openChat(peer, { read: false })
    } else if (hash === '#kciktv-open') showPanel({ list: true })
  })

  return () => {
    stopped = true
    chrome.runtime.onMessage.removeListener(onRuntimeMessage)
    applyButtons({ profileButtons: false })
    // The worker forgets this tab's frames when its port goes; the windows' saved list is kept, so
    // they come back when the feature does.
    try {
      port?.disconnect()
    } catch {}
    port = null
    waiting.clear()
    host.remove()
    navHost.remove()
    byToken.clear()
    wins.clear()
    panel = null
  }
}

/** The top bar button: plain, like the site's own. */
function NAV_CSS() {
  return `
:host { all: initial; }
.nav { position: relative; width: 36px; height: 36px; margin: 0 4px; display: grid; place-items: center; border: 0; border-radius: 8px;
  background: transparent; color: rgba(255,255,255,.88); cursor: pointer; transition: background .15s ease, color .15s ease; }
.nav:hover, .nav.on { background: rgba(255,255,255,.08); color: #fff; }
.nav.has { color: #53FC18; }
.nav svg { width: 21px; height: 21px; fill: none; stroke: currentColor; stroke-width: 1.7; stroke-linecap: round; stroke-linejoin: round; }
.nav .count:empty { display: none; }
.nav .count { position: absolute; top: 1px; right: 0; min-width: 16px; height: 16px; padding: 0 4px; border-radius: 8px; box-sizing: border-box;
  background: #53FC18; color: #0B0C0E; font: 700 10px/16px Inter, ui-sans-serif, system-ui, sans-serif; text-align: center; }
`
}

/** The corner button and the frames: the glass and the shadow are on the frame (inside it, a blur
 *  would only see the frame's own page). */
function CSS() {
  return `
:host { all: initial; }
svg { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; flex: none; }
button { font: inherit; color: inherit; background: none; border: 0; cursor: pointer; }
.fab { position: fixed; left: 18px; bottom: 18px; z-index: 2147483600; width: 44px; height: 44px; border-radius: 22px;
  display: grid; place-items: center; color: rgba(255,255,255,.9);
  background: rgba(20,21,25,.72); backdrop-filter: blur(18px) saturate(1.4); -webkit-backdrop-filter: blur(18px) saturate(1.4);
  border: 1px solid rgba(255,255,255,.10); box-shadow: 0 8px 28px rgba(0,0,0,.35); transition: transform .18s ease, background .18s ease; }
.fab:hover { transform: translateY(-1px); background: rgba(28,29,34,.82); }
.fab.has { color: #53FC18; }
.fab[hidden] { display: none; }
.fab .count:empty { display: none; }
.fab .count { position: absolute; top: -3px; right: -3px; min-width: 18px; height: 18px; padding: 0 5px; border-radius: 9px;
  background: #53FC18; color: #0B0C0E; font: 700 11px/18px Inter, ui-sans-serif, system-ui, sans-serif; text-align: center; box-sizing: border-box; }
.frame { position: fixed; display: block; margin: 0; padding: 0; border: 0; background: transparent; color-scheme: normal; }
.frame[hidden] { display: none; }
.frame.panel { left: 18px; bottom: 72px; z-index: 2147483600; width: 360px; height: min(580px, calc(100vh - 100px)); border-radius: 18px;
  backdrop-filter: blur(24px) saturate(1.5); -webkit-backdrop-filter: blur(24px) saturate(1.5);
  box-shadow: 0 24px 60px rgba(0,0,0,.5); animation: rise .2s cubic-bezier(.3,0,.1,1); }
.frame.panel.docked { left: auto; bottom: auto; height: min(600px, calc(100vh - 90px)); transform-origin: top right; animation: drop .18s cubic-bezier(.3,0,.1,1); }
.frame.win { bottom: 0; border-radius: 14px 14px 0 0; backdrop-filter: blur(24px) saturate(1.5); -webkit-backdrop-filter: blur(24px) saturate(1.5);
  box-shadow: 0 12px 40px rgba(0,0,0,.45); transition: left .2s cubic-bezier(.3,0,.1,1); animation: rise .18s cubic-bezier(.3,0,.1,1); }
.frame.win.sliding { transition: none; }
@keyframes drop { from { opacity: 0; transform: translateY(-6px) scale(.98); } to { opacity: 1; transform: none; } }
@keyframes rise { from { opacity: 0; transform: translateY(8px) scale(.98); } to { opacity: 1; transform: none; } }
`
}
