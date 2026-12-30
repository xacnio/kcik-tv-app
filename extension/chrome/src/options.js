// The options page: categories on the side, each feature as a card with its switch, and its
// settings (drawn from its schema) under it. General holds the master switch and the reset.

import { CATEGORIES, FEATURES, featuresIn } from './features/index.js'
import { bridgedControls, localControls } from './features/schema.js'
import { askWorker, BASE_CSS, confirmBox, controlRow, el, iconSvg, setupPage, switchEl, t } from './pages/common.js'
import { createStore } from './settings.js'

const store = createStore(FEATURES)
const SECTIONS = [...CATEGORIES.map((c) => ({ ...c, kind: 'category' })), { id: 'about', name: 'about', icon: 'about', kind: 'about' }]
const VERSION = chrome.runtime.getManifest().version

let section = 'general'
let query = ''
/** Feature ids whose settings are open. */
const expanded = new Set()
/** Bridged values per feature, as the worker last said ({ available, values }). */
const bridged = new Map()

const nav = el('nav', { class: 'nav' })
const main = el('main', { class: 'main' })
const search = el('input', { class: 'search', type: 'search', placeholder: t('search'), 'aria-label': t('search'), spellcheck: 'false', autocomplete: 'off' })

function go(id) {
  if (!SECTIONS.some((s) => s.id === id)) return
  section = id
  query = ''
  search.value = ''
  if (location.hash !== '#' + id) history.replaceState(null, '', '#' + id)
  render()
  main.scrollTop = 0
}

function renderNav() {
  nav.replaceChildren(
    ...SECTIONS.map((s) => {
      const n = s.kind === 'category' ? featuresIn(s.id).length : null
      return el(
        'button',
        { class: 'nitem' + (s.id === section && !query ? ' on' : ''), type: 'button', 'aria-current': s.id === section && !query ? 'page' : null, onclick: () => go(s.id) },
        iconSvg(s.icon),
        el('span', { class: 'nname' }, t(s.name)),
        n ? el('span', { class: 'ncount' }, String(n)) : null,
      )
    }),
  )
}

function render() {
  renderNav()
  const master = store.master()
  const parts = []
  const paused = master ? null : el('div', { class: 'banner' }, iconSvg('power'), el('span', {}, t('pausedNote')))
  if (query) {
    const q = query.toLocaleLowerCase()
    const found = FEATURES.filter((f) => (t(f.name) + ' ' + t(f.description)).toLocaleLowerCase().includes(q))
    parts.push(head(t('results'), null), paused)
    parts.push(found.length ? el('div', { class: 'cards' }, found.map(card)) : empty(t('noResults'), null))
  } else if (section === 'about') {
    parts.push(head(t('about'), null), about())
  } else {
    const cat = CATEGORIES.find((c) => c.id === section)
    const list = featuresIn(section)
    parts.push(head(t(cat.name), t(cat.desc)), paused)
    if (section === 'general') parts.push(el('div', { class: 'cards' }, masterCard()))
    if (list.length) parts.push(el('div', { class: 'cards' }, list.map(card)))
    else if (section !== 'general') parts.push(empty(t('emptyCategory'), t('emptyCategoryDesc')))
    if (section === 'general') parts.push(el('div', { class: 'cards' }, resetCard()))
  }
  main.replaceChildren(...parts.filter(Boolean))
}

const head = (title, desc) => el('header', { class: 'mhead' }, el('h1', {}, title), desc ? el('p', {}, desc) : null)
const empty = (title, desc) => el('div', { class: 'empty' }, el('div', { class: 'etitle' }, title), desc ? el('div', { class: 'edesc' }, desc) : null)

function masterCard() {
  return el(
    'article',
    { class: 'card' },
    el('div', { class: 'chead' }, el('span', { class: 'ficon' }, iconSvg('power')), texts(t('masterTitle'), t('masterDesc')), switchEl(store.master(), (on) => store.setMaster(on), { label: t('masterTitle') })),
  )
}

function resetCard() {
  const btn = el('button', { class: 'btn danger', type: 'button' }, t('reset'))
  btn.addEventListener('click', async () => {
    if (!(await confirmBox(t('resetConfirmTitle'), t('resetConfirmDesc'), t('reset'), { danger: true }))) return
    await store.reset()
    expanded.clear()
    toast(t('resetDone'))
  })
  return el('article', { class: 'card' }, el('div', { class: 'chead' }, el('span', { class: 'ficon' }, iconSvg('reset')), texts(t('resetTitle'), t('resetDesc')), btn))
}

const texts = (title, desc) => el('div', { class: 'ftexts' }, el('div', { class: 'ftitle' }, title), desc ? el('div', { class: 'fdesc' }, desc) : null)

function card(f) {
  const open = expanded.has(f.id)
  const hasSettings = f.settings.length > 0
  const enabled = store.enabled(f.id)
  const body = el('div', { class: 'cbody', hidden: !open })
  if (open) fillSettings(f, body)
  const more = hasSettings
    ? el('button', { class: 'more' + (open ? ' open' : ''), type: 'button', title: open ? t('hideSettings') : t('showSettings'), 'aria-label': open ? t('hideSettings') : t('showSettings'), 'aria-expanded': String(open) }, iconSvg('chevDown'))
    : null
  const toggleOpen = () => {
    if (!hasSettings) return
    if (expanded.has(f.id)) expanded.delete(f.id)
    else expanded.add(f.id)
    render()
  }
  more?.addEventListener('click', toggleOpen)
  const header = el(
    'div',
    { class: 'chead' + (hasSettings ? ' clickable' : '') },
    el('span', { class: 'ficon' + (enabled && store.master() ? ' live' : '') }, iconSvg(f.icon)),
    texts(t(f.name), t(f.description)),
    more,
    switchEl(enabled, (on) => store.setEnabled(f.id, on), { label: t(f.name) }),
  )
  header.addEventListener('click', (e) => {
    if (e.target === header || e.target.closest('.ftexts, .ficon')) toggleOpen()
  })
  return el('article', { class: 'card' + (open ? ' open' : '') }, header, body)
}

/** The feature's controls: its own values from the store, bridged ones through the worker. */
function fillSettings(f, body) {
  const local = localControls(f)
  const remote = bridgedControls(f)
  const values = store.values(f.id)
  const rows = local.map((c) =>
    controlRow(c, values[c.key], (v) => {
      store.set(f.id, c.key, v).catch((e) => console.error(e))
    }),
  )
  body.append(el('div', { class: 'controls' }, rows))
  if (!remote.length) return
  const box = el('div', { class: 'controls bridged' })
  body.append(box)
  const draw = (r) => {
    const ok = !!(r && r.available)
    box.replaceChildren(
      ok ? null : el('div', { class: 'bnote' }, t('bridgeUnavailable')),
      ...remote.map((c) =>
        controlRow(c, r && r.values && c.key in r.values ? r.values[c.key] : c.default, async (v) => {
          const next = await askWorker({ kcx: 'bridgeSet', feature: f.id, key: c.key, value: v })
          if (next && !next.error) bridged.set(f.id, next)
          draw(bridged.get(f.id))
        }, { disabled: !ok }),
      ),
    )
  }
  draw(bridged.get(f.id))
  askWorker({ kcx: 'bridgeGet', feature: f.id }).then((r) => {
    if (!r || r.error) return
    bridged.set(f.id, r)
    if (box.isConnected) draw(r)
  })
}

function about() {
  const link = (href, label, icon) => el('a', { class: 'btn', href, target: '_blank', rel: 'noopener noreferrer' }, iconSvg(icon), label)
  const details = el('button', { class: 'btn', type: 'button' }, iconSvg('general'), t('extensionPage'))
  details.addEventListener('click', () => chrome.tabs.create({ url: 'chrome://extensions/?id=' + chrome.runtime.id }))
  return el(
    'article',
    { class: 'card about' },
    el(
      'div',
      { class: 'ahead' },
      el('img', { class: 'alogo', src: 'icons/icon48.png', alt: '' }),
      el('div', {}, el('div', { class: 'aname' }, t('appName')), el('div', { class: 'aver' }, t('version', VERSION))),
    ),
    el('p', { class: 'aline' }, t('aboutLine')),
    el('div', { class: 'links' }, link('https://kick.com/', t('openKick'), 'open'), link('https://github.com/sponsors/xacnio', t('sponsor'), 'open'), details),
  )
}

let toastTimer = 0
function toast(text) {
  document.querySelector('.toast')?.remove()
  const n = el('div', { class: 'toast', role: 'status' }, text)
  document.body.append(n)
  clearTimeout(toastTimer)
  toastTimer = setTimeout(() => n.remove(), 2200)
}

const CSS = `
html, body { height: 100%; }
body { background: radial-gradient(1200px 600px at 0% 0%, rgba(83,252,24,.035), transparent 60%), var(--bg); }
.shell { display: grid; grid-template-columns: 248px minmax(0, 1fr); height: 100vh; }
.side { display: flex; flex-direction: column; gap: 14px; padding: 22px 14px; border-right: 1px solid var(--line); background: var(--panel);
  backdrop-filter: blur(24px) saturate(1.3); -webkit-backdrop-filter: blur(24px) saturate(1.3); }
.brand { display: flex; align-items: center; gap: 11px; padding: 0 8px 4px; }
.brand img { width: 32px; height: 32px; border-radius: 9px; }
.brand .name { font-size: 15.5px; font-weight: 700; }
.brand .ver { font-size: 11.5px; color: var(--muted); }
.sfield { display: flex; align-items: center; gap: 8px; height: 36px; padding: 0 12px; border-radius: 18px; background: var(--surface-hi); border: 1px solid var(--line); color: var(--muted); }
.sfield:focus-within { border-color: rgba(83,252,24,.45); }
.sfield svg { width: 16px; height: 16px; }
.search { flex: 1; min-width: 0; height: 100%; background: none; border: 0; outline: 0; color: var(--text); font: inherit; font-size: 13px; }
.search::placeholder { color: rgba(255,255,255,.4); }
.search::-webkit-search-cancel-button { filter: invert(1) opacity(.5); }
.nav { display: flex; flex-direction: column; gap: 2px; }
.nitem { display: flex; align-items: center; gap: 11px; height: 38px; padding: 0 10px; border-radius: 10px; color: var(--soft); text-align: left; }
.nitem svg { width: 17px; height: 17px; color: var(--muted); }
.nitem:hover { background: rgba(255,255,255,.04); color: var(--text); }
.nitem.on { background: var(--surface-hi); color: var(--text); }
.nitem.on svg { color: var(--accent); }
.nname { flex: 1; font-size: 13.5px; }
.ncount { font-size: 11.5px; color: var(--muted); font-variant-numeric: tabular-nums; }
.main { overflow: auto; padding: 34px 40px 60px; }
.main > * { max-width: 760px; }
.mhead { margin-bottom: 18px; }
.mhead h1 { margin: 0; font-size: 22px; font-weight: 650; letter-spacing: -.01em; }
.mhead p { margin: 4px 0 0; color: var(--muted); font-size: 13.5px; }
.banner { display: flex; align-items: center; gap: 10px; margin-bottom: 14px; padding: 11px 14px; border-radius: var(--radius); font-size: 13px; color: #FFC857; background: rgba(255,200,87,.08); border: 1px solid rgba(255,200,87,.14); }
.banner svg { width: 16px; height: 16px; }
.cards { display: flex; flex-direction: column; gap: 10px; margin-bottom: 10px; }
.card { border-radius: 16px; background: var(--surface); border: 1px solid var(--line); overflow: hidden; transition: border-color .15s ease; }
.card.open { border-color: rgba(255,255,255,.11); }
.chead { display: flex; align-items: center; gap: 14px; padding: 14px 16px; }
.chead.clickable { cursor: pointer; }
.ficon.live { color: var(--accent); background: rgba(83,252,24,.10); }
.ftexts { flex: 1; min-width: 0; }
.ftitle { font-size: 14px; font-weight: 600; }
.fdesc { font-size: 12.5px; color: var(--muted); margin-top: 2px; line-height: 1.4; }
.more { width: 30px; height: 30px; border-radius: 15px; display: grid; place-items: center; color: var(--muted); }
.more:hover { background: rgba(255,255,255,.07); color: var(--text); }
.more svg { width: 16px; height: 16px; transition: transform .15s ease; }
.more.open svg { transform: rotate(180deg); }
.cbody { padding: 0 16px 6px 66px; border-top: 1px solid var(--line); }
.controls.bridged { border-top: 1px solid var(--line); }
.controls:empty { display: none; }
.bnote { padding: 12px 0 2px; font-size: 12.5px; color: var(--muted); }
.empty { padding: 48px 24px; text-align: center; border-radius: 16px; border: 1px dashed rgba(255,255,255,.09); }
.empty .etitle { font-size: 14px; color: var(--soft); }
.empty .edesc { font-size: 12.5px; color: var(--muted); margin-top: 4px; }
.about { padding: 20px; }
.ahead { display: flex; align-items: center; gap: 14px; }
.alogo { width: 48px; height: 48px; border-radius: 12px; }
.aname { font-size: 17px; font-weight: 700; }
.aver { font-size: 12.5px; color: var(--muted); }
.aline { margin: 14px 0 16px; color: var(--soft); font-size: 13.5px; }
.links { display: flex; flex-wrap: wrap; gap: 8px; }
.toast { position: fixed; left: 50%; bottom: 28px; transform: translateX(-50%); padding: 10px 16px; border-radius: 12px; font-size: 13px;
  background: rgba(22,23,27,.94); border: 1px solid rgba(255,255,255,.10); box-shadow: 0 14px 40px rgba(0,0,0,.45); animation: fade .15s ease; }
@media (max-width: 720px) { .shell { grid-template-columns: 1fr; height: auto; } .side { border-right: 0; border-bottom: 1px solid var(--line); } .main { padding: 24px 18px 48px; } }
`

setupPage(t('appName') + ' · ' + t('allSettings'))
document.head.append(el('style', {}, BASE_CSS + CSS))
search.addEventListener('input', () => {
  query = search.value.trim()
  render()
})
document.body.append(
  el(
    'div',
    { class: 'shell' },
    el(
      'aside',
      { class: 'side' },
      el('div', { class: 'brand' }, el('img', { src: 'icons/icon32.png', alt: '' }), el('div', {}, el('div', { class: 'name' }, t('appName')), el('div', { class: 'ver' }, t('version', VERSION)))),
      el('label', { class: 'sfield' }, iconSvg('search'), search),
      nav,
    ),
    main,
  ),
)

addEventListener('hashchange', () => go(location.hash.slice(1)))
// The popup asks for a section: when this page is already open, by message; when it opens it, by
// the session value.
chrome.runtime.onMessage.addListener((m, sender) => {
  if (sender.id === chrome.runtime.id && m && typeof m.kcxGoto === 'string') go(m.kcxGoto)
})

store.load().then(async () => {
  const want = location.hash.slice(1)
  if (SECTIONS.some((s) => s.id === want)) section = want
  const got = await chrome.storage.session.get('optionsSection').catch(() => ({}))
  if (got.optionsSection) {
    chrome.storage.session.remove('optionsSection').catch(() => {})
    if (SECTIONS.some((s) => s.id === got.optionsSection)) section = got.optionsSection
  }
  render()
  // Changes from the popup, the hub or another options tab.
  store.subscribe(render)
})
