// The toolbar popup: the master switch, quick switches for each feature, the messenger's entry and
// the way into the options page.

import { CATEGORIES, FEATURES, featuresIn } from './features/index.js'
import { askWorker, BASE_CSS, el, iconSvg, setupPage, switchEl, t } from './pages/common.js'
import { createStore } from './settings.js'

const store = createStore(FEATURES)
const app = el('main', { class: 'popup' })
let status = {}

/** The options page, at a section (the page reads it once, or hears it when already open). */
async function openOptions(section) {
  if (section) {
    await chrome.storage.session.set({ optionsSection: section }).catch(() => {})
    chrome.runtime.sendMessage({ kcxGoto: section }).catch(() => {})
  }
  await chrome.runtime.openOptionsPage()
  window.close()
}

function render() {
  const master = store.master()
  const head = el(
    'header',
    { class: 'head' },
    el('img', { class: 'logo', src: 'icons/icon32.png', alt: '' }),
    el('div', { class: 'brand' }, el('div', { class: 'name' }, t('appName')), el('div', { class: 'sub' }, master ? t('appTagline') : t('paused'))),
    switchEl(master, (on) => store.setMaster(on), { label: t('masterTitle') }),
  )

  const parts = [head]
  if (!master) parts.push(el('div', { class: 'note' }, t('pausedNote')))

  // The messenger's entry: straight to the conversations on kick.com.
  if (store.active('messenger')) {
    const s = status.messenger
    const n = s ? s.unread : 0
    parts.push(
      el(
        'button',
        { class: 'entry', type: 'button', onclick: async () => (await askWorker({ kcx: 'command', feature: 'messenger', name: 'open' }), window.close()) },
        el('span', { class: 'ficon' }, iconSvg('messenger')),
        el('span', { class: 'etexts' }, el('span', { class: 'etitle' }, t('featMessengerName')), el('span', { class: 'esub' }, !s ? t('openOnKick') : !s.linked ? t('notLinked') : n ? t('unreadCount', n) : t('openOnKick'))),
        n ? el('span', { class: 'count' }, String(Math.min(n, 99))) : null,
        iconSvg('chev', 'chev'),
      ),
    )
  }

  parts.push(el('div', { class: 'label sect' }, t('features')))
  parts.push(
    el(
      'div',
      { class: 'group' },
      FEATURES.map((f) =>
        el(
          'div',
          { class: 'frow' + (master ? '' : ' dim') },
          el('span', { class: 'ficon' }, iconSvg(f.icon)),
          el('span', { class: 'etexts' }, el('span', { class: 'etitle' }, t(f.name)), el('span', { class: 'esub' }, t(CATEGORIES.find((c) => c.id === f.category).name))),
          switchEl(store.enabled(f.id), (on) => store.setEnabled(f.id, on), { label: t(f.name) }),
        ),
      ),
    ),
  )

  parts.push(el('div', { class: 'label sect' }, t('categories')))
  parts.push(
    el(
      'div',
      { class: 'group' },
      CATEGORIES.map((c) => {
        const n = featuresIn(c.id).length
        return el(
          'button',
          { class: 'crow-btn', type: 'button', onclick: () => openOptions(c.id) },
          iconSvg(c.icon, 'cicon'),
          el('span', { class: 'cname' }, t(c.name)),
          el('span', { class: 'cnt' + (n ? '' : ' zero') }, String(n)),
          iconSvg('chev', 'chev'),
        )
      }),
    ),
  )

  parts.push(el('footer', {}, el('button', { class: 'btn all', type: 'button', onclick: () => openOptions(null) }, iconSvg('general'), t('allSettings'))))
  app.replaceChildren(...parts)
}

async function refreshStatus() {
  const r = await askWorker({ kcx: 'status' })
  status = (r && r.features) || {}
  render()
}

const CSS = `
body { width: 340px; }
.popup { padding: 14px 12px 12px; }
.head { display: flex; align-items: center; gap: 12px; padding: 2px 4px 12px; }
.logo { width: 32px; height: 32px; border-radius: 9px; flex: none; }
.brand { flex: 1; min-width: 0; }
.brand .name { font-size: 15.5px; font-weight: 700; letter-spacing: .01em; }
.brand .sub { font-size: 12px; color: var(--muted); }
.note { margin: 0 4px 10px; padding: 10px 12px; border-radius: 12px; font-size: 12.5px; color: #FFC857; background: rgba(255,200,87,.09); }
.entry { width: 100%; display: flex; align-items: center; gap: 12px; padding: 10px 12px; border-radius: var(--radius); background: var(--surface); border: 1px solid var(--line); text-align: left; }
.entry:hover { background: var(--surface-hi); }
.etexts { flex: 1; min-width: 0; display: flex; flex-direction: column; }
.etitle { font-size: 13.5px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.esub { font-size: 12px; color: var(--muted); }
.count { min-width: 20px; height: 20px; padding: 0 6px; border-radius: 10px; background: var(--accent); color: var(--accent-ink); font-size: 11px; font-weight: 700; display: grid; place-items: center; }
.chev { width: 15px; height: 15px; color: var(--muted); }
.sect { padding: 14px 6px 6px; }
.group { border-radius: var(--radius); background: var(--surface); border: 1px solid var(--line); overflow: hidden; }
.frow { display: flex; align-items: center; gap: 12px; padding: 10px 12px; }
.frow + .frow, .crow-btn + .crow-btn { border-top: 1px solid var(--line); }
.frow.dim { opacity: .55; }
.crow-btn { width: 100%; display: flex; align-items: center; gap: 12px; height: 40px; padding: 0 12px; text-align: left; }
.crow-btn:hover { background: rgba(255,255,255,.035); }
.cicon { width: 17px; height: 17px; color: var(--muted); }
.cname { flex: 1; font-size: 13.5px; }
.cnt { font-size: 12px; color: var(--soft); font-variant-numeric: tabular-nums; }
.cnt.zero { color: var(--muted); opacity: .7; }
footer { padding-top: 12px; }
.all { width: 100%; }
`

setupPage(t('appName'))
document.head.append(el('style', {}, BASE_CSS + CSS))
document.body.append(app)
store.load().then(() => {
  render()
  // The worker's counts follow a switch change too (the messenger entry comes and goes).
  store.subscribe(() => (render(), refreshStatus()))
  refreshStatus()
})
