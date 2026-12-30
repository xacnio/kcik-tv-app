// Shared by the extension's pages (the popup and the hub frame): element helpers, the switch and
// the settings controls drawn from a feature's schema (styled by the settings view's CSS).

import { iconSvg } from '../icons.js'
import { LANG, T } from '../strings.js'

/** `replaceChildren` that skips null/false (the DOM would print them as "null"/"false"). */
export function fill(node, ...kids) {
  node.replaceChildren(...kids.flat().filter((k) => k != null && k !== false))
}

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
