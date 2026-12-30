// The settings, as one view for a narrow panel (the toolbar popup and the hub frame on kick.com):
// Home (master switch, messenger, categories, About, search) → a category's feature cards, which
// open in place to their settings → About. Everything scrolls inside the view.

import { CATEGORIES, FEATURES, featuresIn } from '../features/index.js'
import { PANELS } from '../features/panels.js'
import { bridgedControls, localControls } from '../features/schema.js'
import { T } from '../strings.js'
import { controlRow, el, iconSvg, switchEl, t, fill } from './common.js'

const SPONSOR = 'https://github.com/sponsors/xacnio'
const KICK = 'https://kick.com/'

/**
 * @param {object} api
 * @param {ReturnType<import('../settings.js').createStore>} api.store
 * @param {(msg: object) => Promise<any>} api.ask  a request to the worker (bridged settings, counts)
 * @param {() => void} [api.openMessenger]  the messenger entry's action (none: no entry)
 * @param {() => void} [api.onBack]  a back arrow on Home (the hub: back to the conversations)
 * @param {() => void} [api.onClose]  a close button on every screen (the hub frame)
 */
export function createSettingsView(api) {
  const { store, ask } = api
  const root = el('div', { class: 'kv' })
  const top = el('div', { class: 'kv-top' })
  const body = el('div', { class: 'kv-body' })
  root.append(top, body)

  /** home | category | about */
  let screen = { name: 'home' }
  let query = ''
  const expanded = new Set()
  const bridged = new Map()
  /** Undone when the screen is drawn again (feature panels' cleanups). */
  let cleanups = []
  let messenger = null
  /** The General screen's reset row is asking "sure?". */
  let confirming = false

  const search = el('input', { class: 'kv-search', type: 'search', placeholder: t('search'), 'aria-label': t('search'), spellcheck: 'false', autocomplete: 'off' })
  const sfield = el('label', { class: 'kv-sfield' }, iconSvg('search'), search)
  /** Home's content under the search field: redrawn alone while typing, so the field keeps focus. */
  const homeList = el('div', {})
  search.addEventListener('input', () => {
    query = search.value.trim()
    for (const fn of cleanups.splice(0)) fn()
    fill(homeList, ...home())
  })

  function go(next) {
    screen = next
    confirming = false
    if (next.name === 'home') {
      query = ''
      search.value = ''
    }
    render()
    body.scrollTop = 0
  }

  const iconBtn = (name, label, onclick) => el('button', { class: 'kv-ibtn', type: 'button', title: label, 'aria-label': label, onclick }, iconSvg(name))

  function drawTop() {
    const close = api.onClose ? iconBtn('close', T.close, api.onClose) : null
    if (screen.name === 'home') {
      const master = store.master()
      fill(top, 
        api.onBack ? iconBtn('back', T.back, api.onBack) : null,
        el('img', { class: 'kv-logo', src: 'icons/icon32.png', alt: '' }),
        el('div', { class: 'kv-titles' }, el('div', { class: 'kv-title' }, t('appName')), el('div', { class: 'kv-sub' }, master ? t('appTagline') : t('paused'))),
        switchEl(master, (on) => store.setMaster(on), { label: t('masterTitle') }),
        close,
      )
      return
    }
    const title = screen.name === 'about' ? t('about') : t(CATEGORIES.find((c) => c.id === screen.cat).name)
    fill(top, iconBtn('back', T.back, () => go({ name: 'home' })), el('div', { class: 'kv-titles' }, el('div', { class: 'kv-title' }, title)), close)
  }

  function drawBody() {
    for (const fn of cleanups.splice(0)) fn()
    const keep = body.scrollTop
    const typing = document.activeElement === search
    const parts = []
    if (!store.master() && screen.name !== 'about') parts.push(el('div', { class: 'kv-note' }, t('pausedNote')))
    if (screen.name === 'home') {
      fill(homeList, ...home())
      parts.push(sfield, homeList)
    } else if (screen.name === 'about') parts.push(about())
    else parts.push(...category(screen.cat))
    fill(body, ...parts)
    body.scrollTop = keep
    if (typing && screen.name === 'home') search.focus()
  }

  function render() {
    drawTop()
    drawBody()
  }

  function home() {
    const out = []
    if (query) {
      const q = query.toLocaleLowerCase()
      const found = FEATURES.filter((f) => (t(f.name) + ' ' + t(f.description)).toLocaleLowerCase().includes(q))
      out.push(el('div', { class: 'kv-label' }, t('results')))
      out.push(found.length ? el('div', { class: 'kv-cards' }, found.map(card)) : empty(t('noResults'), null))
      return out
    }
    if (api.openMessenger && store.active('messenger')) {
      const n = messenger ? messenger.unread : 0
      const sub = !messenger ? t('openChats') : !messenger.linked ? t('notLinked') : n ? t('unreadCount', n) : t('openChats')
      out.push(
        el(
          'button',
          { class: 'kv-entry', type: 'button', onclick: () => api.openMessenger() },
          el('span', { class: 'kv-ficon live' }, iconSvg('messenger')),
          el('span', { class: 'kv-texts' }, el('span', { class: 'kv-name' }, t('featMessengerName')), el('span', { class: 'kv-desc' }, sub)),
          n ? el('span', { class: 'kv-count' }, String(Math.min(n, 99))) : null,
          iconSvg('chev', 'kv-chev'),
        ),
      )
    }
    out.push(el('div', { class: 'kv-label' }, t('categories')))
    const row = (icon, name, count, onclick) =>
      el('button', { class: 'kv-row', type: 'button', onclick }, iconSvg(icon, 'kv-cicon'), el('span', { class: 'kv-rname' }, name), count, iconSvg('chev', 'kv-chev'))
    out.push(
      el(
        'div',
        { class: 'kv-group' },
        // Empty categories stay hidden until a feature lands in them; General always has the master switch and reset.
        CATEGORIES.filter((c) => c.id === 'general' || featuresIn(c.id).length).map((c) => {
          const n = featuresIn(c.id).length
          return row(c.icon, t(c.name), n ? el('span', { class: 'kv-cnt' }, String(n)) : null, () => go({ name: 'category', cat: c.id }))
        }),
      ),
    )
    out.push(el('div', { class: 'kv-group kv-gap' }, row('about', t('about'), null, () => go({ name: 'about' }))))
    return out
  }

  function category(id) {
    const cat = CATEGORIES.find((c) => c.id === id)
    const list = featuresIn(id)
    const out = [el('div', { class: 'kv-lead' }, t(cat.desc))]
    if (id === 'general') out.push(el('div', { class: 'kv-cards' }, masterCard()))
    if (list.length) out.push(el('div', { class: 'kv-cards' }, list.map(card)))
    else if (id !== 'general') out.push(empty(t('emptyCategory'), t('emptyCategoryDesc')))
    if (id === 'general') out.push(el('div', { class: 'kv-cards' }, resetCard()))
    return out
  }

  const texts = (name, desc) => el('div', { class: 'kv-texts' }, el('div', { class: 'kv-name' }, name), desc ? el('div', { class: 'kv-desc' }, desc) : null)
  const empty = (title, desc) => el('div', { class: 'kv-empty' }, el('div', { class: 'kv-etitle' }, title), desc ? el('div', { class: 'kv-edesc' }, desc) : null)

  function masterCard() {
    return el('div', { class: 'kv-card' }, el('div', { class: 'kv-chead' }, el('span', { class: 'kv-ficon' }, iconSvg('power')), texts(t('masterTitle'), t('masterDesc')), switchEl(store.master(), (on) => store.setMaster(on), { label: t('masterTitle') })))
  }

  /** Reset asks inside the card: no dialog over a panel this small. */
  function resetCard() {
    const head = el('div', { class: 'kv-chead' }, el('span', { class: 'kv-ficon' }, iconSvg('reset')), texts(t('resetTitle'), t('resetDesc')))
    if (!confirming) {
      head.append(el('button', { class: 'kv-btn danger', type: 'button', onclick: () => ((confirming = true), drawBody()) }, t('reset')))
      return el('div', { class: 'kv-card' }, head)
    }
    const ask = el(
      'div',
      { class: 'kv-confirm', role: 'alertdialog', 'aria-label': t('resetConfirmTitle') },
      el('div', { class: 'kv-name' }, t('resetConfirmTitle')),
      el('div', { class: 'kv-desc' }, t('resetConfirmDesc')),
      el(
        'div',
        { class: 'kv-btns' },
        el('button', { class: 'kv-btn', type: 'button', onclick: () => ((confirming = false), drawBody()) }, T.cancel),
        el('button', {
          class: 'kv-btn solid-danger',
          type: 'button',
          onclick: async () => {
            confirming = false
            expanded.clear()
            await store.reset()
            drawBody()
            flash(t('resetDone'))
          },
        }, t('reset')),
      ),
    )
    return el('div', { class: 'kv-card open' }, head, ask)
  }

  function card(f) {
    const open = expanded.has(f.id)
    const panel = PANELS[f.id]
    const hasMore = f.settings.length > 0 || typeof panel === 'function'
    const enabled = store.enabled(f.id)
    const toggleOpen = () => {
      if (!hasMore) return
      if (open) expanded.delete(f.id)
      else expanded.add(f.id)
      drawBody()
    }
    const more = hasMore
      ? el('button', { class: 'kv-more' + (open ? ' open' : ''), type: 'button', title: open ? t('hideSettings') : t('showSettings'), 'aria-label': open ? t('hideSettings') : t('showSettings'), 'aria-expanded': String(open), onclick: toggleOpen }, iconSvg('chevDown'))
      : null
    const head = el(
      'div',
      { class: 'kv-chead' + (hasMore ? ' click' : '') },
      el('span', { class: 'kv-ficon' + (enabled && store.master() ? ' live' : '') }, iconSvg(f.icon)),
      texts(t(f.name), t(f.description)),
      more,
      switchEl(enabled, (on) => store.setEnabled(f.id, on), { label: t(f.name) }),
    )
    head.addEventListener('click', (e) => {
      if (e.target.closest('.kv-texts, .kv-ficon')) toggleOpen()
    })
    const c = el('div', { class: 'kv-card' + (open ? ' open' : '') }, head)
    if (open) c.append(settingsOf(f))
    return c
  }

  /** The feature's controls (its own values from the store, bridged ones through the worker), then its panel. */
  function settingsOf(f) {
    const box = el('div', { class: 'kv-cbody' })
    const values = store.values(f.id)
    box.append(el('div', { class: 'kv-controls' }, localControls(f).map((c) => controlRow(c, values[c.key], (v) => store.set(f.id, c.key, v).catch((e) => console.error(e))))))
    const remote = bridgedControls(f)
    if (remote.length) {
      const rbox = el('div', { class: 'kv-controls kv-bridged' })
      const draw = (r) => {
        const ok = !!(r && r.available)
        fill(rbox, 
          ok || !r ? null : el('div', { class: 'kv-bnote' }, t('bridgeUnavailable')),
          ...remote.map((c) =>
            controlRow(c, r && r.values && c.key in r.values ? r.values[c.key] : c.default, async (v) => {
              const next = await ask({ kcx: 'bridgeSet', feature: f.id, key: c.key, value: v })
              if (next && !next.error) bridged.set(f.id, next)
              draw(bridged.get(f.id))
            }, { disabled: !ok }),
          ),
        )
      }
      draw(bridged.get(f.id))
      ask({ kcx: 'bridgeGet', feature: f.id }).then((r) => {
        if (!r || r.error) return
        bridged.set(f.id, r)
        if (rbox.isConnected) draw(r)
      })
      box.append(rbox)
    }
    const panel = PANELS[f.id]
    if (typeof panel === 'function' && store.active(f.id)) {
      try {
        const node = panel({ settings: () => store.values(f.id), set: (k, v) => store.set(f.id, k, v), t: T, onCleanup: (fn) => cleanups.push(fn) })
        if (node) box.append(el('div', { class: 'kv-panel' }, node))
      } catch (e) {
        console.error('[KCIKTV] panel failed', f.id, e)
      }
    }
    return box
  }

  function about() {
    const link = (href, label) => el('a', { class: 'kv-btn', href, target: '_blank', rel: 'noopener noreferrer' }, iconSvg('open'), label)
    return el(
      'div',
      { class: 'kv-card kv-about' },
      el('div', { class: 'kv-ahead' }, el('img', { class: 'kv-alogo', src: 'icons/icon48.png', alt: '' }), el('div', {}, el('div', { class: 'kv-aname' }, t('appName')), el('div', { class: 'kv-desc' }, t('version', chrome.runtime.getManifest().version)))),
      el('div', { class: 'kv-aline' }, t('aboutLine')),
      el('div', { class: 'kv-links' }, link(SPONSOR, t('sponsor')), link(KICK, t('openKick'))),
    )
  }

  let flashTimer = 0
  function flash(text) {
    root.querySelector('.kv-flash')?.remove()
    const n = el('div', { class: 'kv-flash', role: 'status' }, text)
    root.append(n)
    clearTimeout(flashTimer)
    flashTimer = setTimeout(() => n.remove(), 2200)
  }

  /** The messenger's count, from the worker. */
  async function refreshStatus() {
    const r = await ask({ kcx: 'status' })
    messenger = (r && r.features && r.features.messenger) || null
    if (screen.name === 'home' && !query) drawBody()
  }

  const unsub = store.subscribe(() => {
    render()
    refreshStatus()
  })
  store.load().then(() => {
    render()
    refreshStatus()
  })
  render()

  return {
    root,
    /** Drawn again (and the counts asked again): when the view comes back on screen. */
    refresh() {
      render()
      refreshStatus()
    },
    /** Back to Home. */
    home: () => go({ name: 'home' }),
    destroy() {
      unsub()
      for (const fn of cleanups.splice(0)) fn()
      root.remove()
    },
  }
}

/** The view's look, scoped to .kv so it sits in pages with their own styles (the hub frame). */
export const SETTINGS_CSS = `
.kv { --surface: rgba(255,255,255,.045); --surface-hi: rgba(255,255,255,.075); --line: rgba(255,255,255,.07); --soft: rgba(255,255,255,.78);
  --muted: #8C9099; --accent: #53FC18; --ink: #0B0C0E; --danger: #FF8A80;
  position: relative; display: flex; flex-direction: column; height: 100%; min-height: 0; color: #fff;
  font: 14px/1.45 Inter, ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif; }
:where(.kv) * { box-sizing: border-box; }
:where(.kv) button { font: inherit; color: inherit; background: none; border: 0; padding: 0; cursor: pointer; }
.kv button:focus-visible, .kv select:focus-visible, .kv input:focus-visible, .kv a:focus-visible { outline: 2px solid rgba(83,252,24,.55); outline-offset: 2px; }
:where(.kv) svg { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; flex: none; }
.kv [hidden] { display: none !important; }
.kv-top { flex: none; display: flex; align-items: center; gap: 8px; min-height: 58px; padding: 10px 10px 10px 14px; border-bottom: 1px solid var(--line); }
.kv-logo { width: 30px; height: 30px; border-radius: 8px; flex: none; }
.kv-titles { flex: 1; min-width: 0; }
.kv-title { font-size: 15.5px; font-weight: 650; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.kv-sub { font-size: 12px; color: var(--muted); }
.kv-ibtn { width: 34px; height: 34px; flex: none; border-radius: 17px; display: grid; place-items: center; color: rgba(255,255,255,.75); }
.kv-ibtn:hover { background: rgba(255,255,255,.07); color: #fff; }
.kv-top .switch { margin: 0 4px; }
.kv-body { flex: 1; min-height: 0; overflow: auto; padding: 12px 12px 16px; }
.kv-note { margin-bottom: 10px; padding: 10px 12px; border-radius: 12px; font-size: 12.5px; color: #FFC857; background: rgba(255,200,87,.09); }
.kv-sfield { display: flex; align-items: center; gap: 8px; height: 38px; padding: 0 12px; margin-bottom: 10px; border-radius: 19px; background: var(--surface-hi); border: 1px solid var(--line); color: var(--muted); }
.kv-sfield:focus-within { border-color: rgba(83,252,24,.45); }
.kv-sfield svg { width: 16px; height: 16px; }
.kv .kv-search { flex: 1; min-width: 0; height: 100%; padding: 0; background: none; border: 0; outline: 0; color: #fff; font: inherit; font-size: 13.5px; }
.kv-search::placeholder { color: rgba(255,255,255,.4); }
.kv-search::-webkit-search-cancel-button { filter: invert(1) opacity(.5); }
.kv-label { padding: 12px 6px 6px; font-size: 11.5px; font-weight: 600; letter-spacing: .04em; text-transform: uppercase; color: var(--muted); }
.kv-lead { padding: 0 4px 10px; font-size: 12.5px; color: var(--muted); }
.kv-entry { width: 100%; display: flex; align-items: center; gap: 12px; padding: 10px 12px; border-radius: 14px; background: var(--surface); border: 1px solid var(--line); text-align: left; }
.kv-entry:hover { background: var(--surface-hi); }
.kv-count { min-width: 20px; height: 20px; padding: 0 6px; border-radius: 10px; background: var(--accent); color: var(--ink); font-size: 11px; font-weight: 700; display: grid; place-items: center; }
.kv-chev { width: 15px !important; height: 15px !important; color: var(--muted); }
.kv-group { border-radius: 14px; background: var(--surface); border: 1px solid var(--line); overflow: hidden; }
.kv-gap { margin-top: 10px; }
.kv-row { width: 100%; display: flex; align-items: center; gap: 12px; height: 44px; padding: 0 12px; text-align: left; }
.kv-row + .kv-row { border-top: 1px solid var(--line); }
.kv-row:hover { background: rgba(255,255,255,.035); }
.kv-cicon { width: 17px !important; height: 17px !important; color: var(--muted); }
.kv-rname { flex: 1; font-size: 13.5px; }
.kv-cnt { font-size: 12px; color: var(--soft); font-variant-numeric: tabular-nums; }
.kv-cnt.zero { color: var(--muted); opacity: .7; }
.kv-cards { display: flex; flex-direction: column; gap: 8px; margin-bottom: 8px; }
.kv-card { border-radius: 14px; background: var(--surface); border: 1px solid var(--line); overflow: hidden; }
.kv-card.open { border-color: rgba(255,255,255,.11); }
.kv-chead { display: flex; align-items: center; gap: 12px; padding: 12px; }
.kv-chead.click { cursor: pointer; }
.kv-ficon { width: 34px; height: 34px; flex: none; display: grid; place-items: center; border-radius: 10px; background: var(--surface-hi); color: rgba(255,255,255,.88); }
.kv-ficon svg { width: 18px; height: 18px; }
.kv-ficon.live { color: var(--accent); background: rgba(83,252,24,.10); }
.kv-texts { flex: 1; min-width: 0; display: flex; flex-direction: column; }
.kv-name { font-size: 13.5px; font-weight: 600; }
.kv-desc { font-size: 12px; color: var(--muted); line-height: 1.4; margin-top: 1px; }
.kv-more { width: 28px; height: 28px; flex: none; border-radius: 14px; display: grid; place-items: center; color: var(--muted); }
.kv-more:hover { background: rgba(255,255,255,.07); color: #fff; }
.kv-more svg { width: 16px; height: 16px; transition: transform .15s ease; }
.kv-more.open svg { transform: rotate(180deg); }
.kv-cbody { padding: 0 12px 4px; border-top: 1px solid var(--line); }
.kv-controls:empty { display: none; }
.kv-bridged { border-top: 1px solid var(--line); }
.kv-controls:first-child { border-top: 0; }
.kv-bnote { padding: 10px 0 0; font-size: 12px; color: var(--muted); }
.kv-panel { padding: 8px 0; border-top: 1px solid var(--line); }
.kv-empty { padding: 36px 18px; text-align: center; border-radius: 14px; border: 1px dashed rgba(255,255,255,.09); }
.kv-etitle { font-size: 13.5px; color: var(--soft); }
.kv-edesc { font-size: 12px; color: var(--muted); margin-top: 4px; }
.kv-btn { display: inline-flex; align-items: center; justify-content: center; gap: 7px; flex: none; height: 34px; padding: 0 14px; border-radius: 17px; font-size: 13px; font-weight: 600;
  background: var(--surface-hi); color: #fff; text-decoration: none; transition: background .15s ease; }
.kv .kv-btn:hover { background: rgba(255,255,255,.11); }
.kv .kv-btn.danger { background: rgba(255,90,80,.14); color: var(--danger); }
.kv .kv-btn.danger:hover { background: rgba(255,90,80,.2); }
.kv .kv-btn.solid-danger { background: #FF5A50; color: #fff; }
.kv .kv-btn.solid-danger:hover { background: #FF6E65; }
.kv-btn svg { width: 15px; height: 15px; }
.kv-confirm { margin: 0 12px 12px; padding: 12px; border-radius: 12px; background: rgba(255,90,80,.07); border: 1px solid rgba(255,90,80,.16); }
.kv-btns { display: flex; gap: 8px; margin-top: 10px; }
.kv-btns .kv-btn { flex: 1; }
.kv-about { padding: 16px; }
.kv-ahead { display: flex; align-items: center; gap: 12px; }
.kv-alogo { width: 44px; height: 44px; border-radius: 11px; }
.kv-aname { font-size: 16px; font-weight: 700; }
.kv-aline { margin: 12px 0 14px; font-size: 13px; color: var(--soft); }
.kv-links { display: flex; flex-wrap: wrap; gap: 8px; }
.kv-flash { position: absolute; left: 50%; bottom: 16px; transform: translateX(-50%); padding: 9px 14px; border-radius: 12px; font-size: 12.5px; white-space: nowrap;
  background: rgba(22,23,27,.95); border: 1px solid rgba(255,255,255,.10); box-shadow: 0 14px 40px rgba(0,0,0,.45); }
.kv .switch { position: relative; flex: none; width: 36px; height: 21px; border-radius: 11px; background: rgba(255,255,255,.16); transition: background .15s ease; }
.kv .switch::after { content: ''; position: absolute; top: 3px; left: 3px; width: 15px; height: 15px; border-radius: 50%; background: #fff; transition: transform .15s ease, background .15s ease; }
.kv .switch[aria-checked="true"] { background: var(--accent); }
.kv .switch[aria-checked="true"]::after { transform: translateX(15px); background: var(--ink); }
.kv .switch:disabled { opacity: .4; cursor: default; }
.kv .crow { display: flex; align-items: center; gap: 12px; padding: 11px 0; }
.kv .crow + .crow { border-top: 1px solid var(--line); }
.kv .crow.off { opacity: .55; }
.kv .ctexts { flex: 1; min-width: 0; }
.kv .clabel { display: block; font-size: 13px; color: #fff; }
.kv .cdesc { font-size: 11.5px; color: var(--muted); line-height: 1.4; margin-top: 2px; }
.kv select, .kv .cfield { flex: none; height: 32px; padding: 0 10px; border-radius: 10px; border: 1px solid var(--line); background: var(--surface-hi); color: #fff; font: inherit; font-size: 12.5px; }
.kv select { max-width: 170px; text-overflow: ellipsis; }
.kv select option { background: #16171B; color: #fff; }
.kv .cfield { width: 150px; } .kv .cfield.short { width: 80px; }
.kv .cslider { display: flex; align-items: center; gap: 8px; }
.kv .cslider input { flex: none; width: 110px; accent-color: var(--accent); }
.kv .cnum { min-width: 40px; text-align: right; font-size: 12px; color: var(--soft); font-variant-numeric: tabular-nums; }
.kv .ccolor { flex: none; width: 40px; height: 28px; padding: 0; border: 1px solid var(--line); border-radius: 8px; background: none; cursor: pointer; }
.kv ::-webkit-scrollbar { width: 8px; } .kv ::-webkit-scrollbar-thumb { background: rgba(255,255,255,.12); border-radius: 4px; }
`
