// Shared by the popup and the options page: element helpers, the switch, the settings controls
// (drawn from a feature's schema) and the look both pages share.

import { iconSvg } from '../icons.js'
import { LANG, T } from '../strings.js'

export function el(tag, attrs = {}, ...kids) {
  const e = document.createElement(tag)
  for (const [k, v] of Object.entries(attrs)) {
    if (k === 'class') e.className = v
    else if (k.startsWith('on') && typeof v === 'function') e.addEventListener(k.slice(2), v)
    else if (v != null && v !== false) e.setAttribute(k, v === true ? '' : v)
  }
  for (const k of kids.flat()) if (k != null && k !== false) e.append(k.nodeType ? k : document.createTextNode(String(k)))
  return e
}

/** A string by key (a function's result with `args`); the key itself when it is missing. */
export function t(key, ...args) {
  const v = T[key]
  return typeof v === 'function' ? v(...args) : v == null ? key : v
}

/** A request to the worker (see background.js). */
export function askWorker(msg) {
  return chrome.runtime.sendMessage(msg).catch(() => ({ error: 'unreachable' }))
}

/** An on/off switch; `onchange(next)` runs on the user's click. */
export function switchEl(on, onchange, { label, disabled } = {}) {
  const b = el('button', { class: 'switch', type: 'button', role: 'switch', 'aria-checked': String(!!on), 'aria-label': label || null, disabled: !!disabled })
  b.addEventListener('click', (e) => {
    e.stopPropagation()
    const next = b.getAttribute('aria-checked') !== 'true'
    b.setAttribute('aria-checked', String(next))
    onchange(next)
  })
  return b
}

/** One setting's row, drawn from its control; `onchange(value)` gets the new value. */
export function controlRow(c, value, onchange, { disabled } = {}) {
  const id = 'c-' + Math.random().toString(36).slice(2, 9)
  const texts = el('div', { class: 'ctexts' }, el('label', { class: 'clabel', for: id }, t(c.label)), c.desc ? el('div', { class: 'cdesc' }, t(c.desc)) : null)
  let input
  switch (c.type) {
    case 'toggle':
      input = switchEl(value, onchange, { label: t(c.label), disabled })
      input.id = id
      break
    case 'select':
      input = el('select', { id, disabled: !!disabled }, c.options.map((o) => el('option', { value: o.value, selected: o.value === value }, t(o.label))))
      input.addEventListener('change', () => onchange(input.value))
      break
    case 'number': {
      const show = el('span', { class: 'cnum' }, format(c, value))
      if (c.slider) {
        input = el('div', { class: 'cslider' }, el('input', { id, type: 'range', min: c.min, max: c.max, step: c.step || 'any', value, disabled: !!disabled }), show)
        const r = input.firstChild
        r.addEventListener('input', () => (show.textContent = format(c, Number(r.value))))
        r.addEventListener('change', () => onchange(Number(r.value)))
      } else {
        input = el('input', { id, type: 'number', class: 'cfield short', min: c.min, max: c.max, step: c.step || 'any', value, disabled: !!disabled })
        input.addEventListener('change', () => {
          const n = Number(input.value)
          if (input.value.trim() !== '' && Number.isFinite(n)) onchange(n)
        })
      }
      break
    }
    case 'text':
      input = el('input', { id, type: 'text', class: 'cfield', maxlength: c.maxLength, value, placeholder: c.placeholder ? t(c.placeholder) : null, spellcheck: 'false', autocomplete: 'off', disabled: !!disabled })
      input.addEventListener('change', () => onchange(input.value))
      break
    case 'color':
      input = el('input', { id, type: 'color', class: 'ccolor', value, disabled: !!disabled })
      input.addEventListener('change', () => onchange(input.value))
      break
  }
  return el('div', { class: 'crow' + (c.type === 'toggle' ? ' ctoggle' : '') + (disabled ? ' off' : '') }, texts, input)
}

const format = (c, v) => (c.unit ? `${v} ${c.unit}` : String(v))

export { iconSvg }

/** Sets the page's language and title. */
export function setupPage(title) {
  document.documentElement.lang = LANG
  document.title = title
}

/** The two pages' common look: dark, flat, a little glass where something floats. */
export const BASE_CSS = `
:root { color-scheme: dark; --bg: #0B0C0E; --panel: rgba(20,21,25,.72); --surface: rgba(255,255,255,.045); --surface-hi: rgba(255,255,255,.075);
  --line: rgba(255,255,255,.07); --text: #fff; --soft: rgba(255,255,255,.78); --muted: #8C9099; --accent: #53FC18; --accent-ink: #0B0C0E;
  --danger: #FF8A80; --radius: 14px; }
* { box-sizing: border-box; }
html, body { margin: 0; padding: 0; background: var(--bg); color: var(--text); font: 14px/1.45 Inter, ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif; }
button { font: inherit; color: inherit; background: none; border: 0; padding: 0; cursor: pointer; }
button:focus-visible, select:focus-visible, input:focus-visible, a:focus-visible { outline: 2px solid rgba(83,252,24,.55); outline-offset: 2px; }
a { color: inherit; }
svg { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; flex: none; }
[hidden] { display: none !important; }
.muted { color: var(--muted); }
.label { font-size: 11.5px; font-weight: 600; letter-spacing: .04em; text-transform: uppercase; color: var(--muted); }
.switch { position: relative; flex: none; width: 36px; height: 21px; border-radius: 11px; background: rgba(255,255,255,.16); transition: background .15s ease; }
.switch::after { content: ''; position: absolute; top: 3px; left: 3px; width: 15px; height: 15px; border-radius: 50%; background: #fff; transition: transform .15s ease, background .15s ease; }
.switch[aria-checked="true"] { background: var(--accent); }
.switch[aria-checked="true"]::after { transform: translateX(15px); background: var(--accent-ink); }
.switch:disabled { opacity: .4; cursor: default; }
.ficon { width: 36px; height: 36px; flex: none; display: grid; place-items: center; border-radius: 11px; background: var(--surface-hi); color: rgba(255,255,255,.88); }
.ficon svg { width: 19px; height: 19px; }
.btn { display: inline-flex; align-items: center; justify-content: center; gap: 8px; height: 38px; padding: 0 16px; border-radius: 19px; font-size: 13.5px; font-weight: 600;
  background: var(--surface-hi); color: var(--text); transition: background .15s ease; text-decoration: none; }
.btn:hover { background: rgba(255,255,255,.11); }
.btn.primary { background: var(--accent); color: var(--accent-ink); } .btn.primary:hover { background: #6BFF36; }
.btn.danger { background: rgba(255,90,80,.14); color: var(--danger); } .btn.danger:hover { background: rgba(255,90,80,.2); }
.btn.solid-danger { background: #FF5A50; color: #fff; } .btn.solid-danger:hover { background: #FF6E65; }
.btn svg { width: 16px; height: 16px; }
.crow { display: flex; align-items: center; gap: 16px; padding: 12px 0; }
.crow + .crow { border-top: 1px solid var(--line); }
.crow.off { opacity: .55; }
.ctexts { flex: 1; min-width: 0; }
.clabel { display: block; font-size: 13.5px; color: var(--text); }
.cdesc { font-size: 12px; color: var(--muted); line-height: 1.4; margin-top: 2px; }
select, .cfield { height: 34px; padding: 0 10px; border-radius: 10px; border: 1px solid var(--line); background: var(--surface-hi); color: var(--text); font: inherit; font-size: 13px; }
select { padding-right: 28px; max-width: 220px; }
select option { background: #16171B; color: #fff; }
.cfield { width: 220px; } .cfield.short { width: 96px; }
.cslider { display: flex; align-items: center; gap: 10px; }
.cslider input { width: 160px; accent-color: var(--accent); }
.cnum { min-width: 44px; text-align: right; font-size: 12.5px; color: var(--soft); font-variant-numeric: tabular-nums; }
.ccolor { width: 40px; height: 28px; padding: 0; border: 1px solid var(--line); border-radius: 8px; background: none; cursor: pointer; }
.shade { position: fixed; inset: 0; z-index: 10; display: grid; place-items: center; background: rgba(0,0,0,.5); animation: fade .15s ease; }
.dialog { width: min(380px, calc(100vw - 32px)); padding: 22px 22px 18px; border-radius: 18px; background: rgba(22,23,27,.94);
  backdrop-filter: blur(24px) saturate(1.4); border: 1px solid rgba(255,255,255,.10); box-shadow: 0 24px 60px rgba(0,0,0,.55); animation: pop .15s cubic-bezier(.3,0,.1,1); }
.dialog h2 { margin: 0 0 8px; font-size: 16px; font-weight: 600; }
.dialog p { margin: 0 0 18px; font-size: 13px; color: var(--soft); }
.dialog .row { display: flex; gap: 8px; } .dialog .row .btn { flex: 1; }
@keyframes fade { from { opacity: 0; } to { opacity: 1; } }
@keyframes pop { from { opacity: 0; transform: scale(.97); } to { opacity: 1; transform: none; } }
::-webkit-scrollbar { width: 8px; } ::-webkit-scrollbar-thumb { background: rgba(255,255,255,.12); border-radius: 4px; }
`

/** A yes/no box over the page; resolves true on yes. */
export function confirmBox(title, text, yes, { danger } = {}) {
  return new Promise((resolve) => {
    const done = (v) => {
      shade.remove()
      removeEventListener('keydown', onKey, true)
      resolve(v)
    }
    const onKey = (e) => e.key === 'Escape' && done(false)
    const ok = el('button', { class: 'btn ' + (danger ? 'solid-danger' : 'primary'), type: 'button', onclick: () => done(true) }, yes)
    const shade = el(
      'div',
      { class: 'shade', onclick: (e) => e.target === shade && done(false) },
      el('div', { class: 'dialog', role: 'alertdialog', 'aria-modal': 'true' }, el('h2', {}, title), el('p', {}, text), el('div', { class: 'row' }, el('button', { class: 'btn', type: 'button', onclick: () => done(false) }, t('cancel')), ok)),
    )
    addEventListener('keydown', onKey, true)
    document.body.append(shade)
    ok.focus()
  })
}
