// Checks the feature definitions once, so a mistake shows in the tests (and the worker's console)
// instead of as a broken menu.

import { clampValue, CONTROL_TYPES } from './schema.js'

const ID = /^[a-z][a-z0-9-]{1,31}$/
const KEY = /^[a-zA-Z][a-zA-Z0-9]{0,31}$/
// Path data only: icons are set as a `d` attribute, never as markup.
const PATH = /^[MmLlHhVvCcSsQqTtAaZz0-9.,\s-]+$/

/**
 * Every problem found (empty when all is well).
 * @param {object[]} features
 * @param {{ categories: {id:string}[], strings?: Record<string, object>, hooks?: Record<string, Record<string, unknown>> }} opts
 *   `strings`: the language tables each key must be in; `hooks`: context → (feature id → hook).
 */
export function validateFeatures(features, { categories, strings = {}, hooks = {} }) {
  const errors = []
  const cats = new Set(categories.map((c) => c.id))
  const ids = new Set()
  const tables = Object.entries(strings)
  const str = (where, key, optional) => {
    if (key == null && optional) return
    if (typeof key !== 'string' || !key) return errors.push(`${where}: missing string key`)
    for (const [lang, t] of tables) if (!(key in t)) errors.push(`${where}: string "${key}" missing in ${lang}`)
  }

  if (!Array.isArray(features)) return ['features must be an array']
  for (const f of features) {
    const id = f && f.id
    const at = `feature ${JSON.stringify(id)}`
    if (typeof id !== 'string' || !ID.test(id)) {
      errors.push(`${at}: id must match ${ID}`)
      continue
    }
    if (ids.has(id)) errors.push(`${at}: duplicate id`)
    ids.add(id)
    if (!cats.has(f.category)) errors.push(`${at}: unknown category ${JSON.stringify(f.category)}`)
    str(`${at} name`, f.name)
    str(`${at} description`, f.description)
    const icon = Array.isArray(f.icon) ? f.icon : [f.icon]
    if (!icon.length || !icon.every((d) => typeof d === 'string' && PATH.test(d))) errors.push(`${at}: icon must be SVG path data`)
    if (typeof f.defaultEnabled !== 'boolean') errors.push(`${at}: defaultEnabled must be a boolean`)
    if (f.live != null && typeof f.live !== 'boolean') errors.push(`${at}: live must be a boolean`)
    if (f.match != null && typeof f.match !== 'function') errors.push(`${at}: match must be a function`)
    if (!Array.isArray(f.settings)) {
      errors.push(`${at}: settings must be an array`)
      continue
    }
    const keys = new Set()
    for (const c of f.settings) {
      const cat = `${at} setting ${JSON.stringify(c && c.key)}`
      if (!c || typeof c.key !== 'string' || !KEY.test(c.key)) {
        errors.push(`${cat}: key must match ${KEY}`)
        continue
      }
      if (keys.has(c.key)) errors.push(`${cat}: duplicate key`)
      keys.add(c.key)
      if (!CONTROL_TYPES.includes(c.type)) {
        errors.push(`${cat}: unknown type ${JSON.stringify(c.type)}`)
        continue
      }
      if (c.store != null && c.store !== 'bridge') errors.push(`${cat}: store must be 'bridge' or absent`)
      str(`${cat} label`, c.label)
      str(`${cat} desc`, c.desc, true)
      errors.push(...controlErrors(c, cat, str))
      if (!errors.some((e) => e.startsWith(cat)) && !sameValue(clampValue(c, c.default), c.default)) errors.push(`${cat}: default doesn't fit its own constraints`)
    }
  }
  for (const [context, map] of Object.entries(hooks)) {
    for (const [id, hook] of Object.entries(map || {})) {
      if (!ids.has(id)) errors.push(`${context} hook for unknown feature "${id}"`)
      if (typeof hook !== 'function') errors.push(`${context} hook "${id}" must be a function`)
    }
  }
  return errors
}

function controlErrors(c, at, str) {
  const out = []
  switch (c.type) {
    case 'toggle':
      if (typeof c.default !== 'boolean') out.push(`${at}: default must be a boolean`)
      break
    case 'select': {
      if (!Array.isArray(c.options) || !c.options.length) {
        out.push(`${at}: options must be a non-empty array`)
        break
      }
      const values = new Set()
      for (const o of c.options) {
        if (!o || typeof o.value !== 'string') out.push(`${at}: option values must be strings`)
        else if (values.has(o.value)) out.push(`${at}: duplicate option ${JSON.stringify(o.value)}`)
        else values.add(o.value)
        str(`${at} option`, o && o.label)
      }
      if (!values.has(c.default)) out.push(`${at}: default must be one of the options`)
      break
    }
    case 'number':
      if (![c.min, c.max, c.default].every(Number.isFinite)) out.push(`${at}: min, max and default must be numbers`)
      else if (c.min >= c.max) out.push(`${at}: min must be below max`)
      else if (c.default < c.min || c.default > c.max) out.push(`${at}: default out of range`)
      if (c.step != null && !(Number.isFinite(c.step) && c.step > 0)) out.push(`${at}: step must be a positive number`)
      if (c.unit != null && typeof c.unit !== 'string') out.push(`${at}: unit must be a string`)
      break
    case 'text':
      if (!Number.isInteger(c.maxLength) || c.maxLength < 1 || c.maxLength > 2000) out.push(`${at}: maxLength must be an integer from 1 to 2000`)
      if (typeof c.default !== 'string') out.push(`${at}: default must be a string`)
      str(`${at} placeholder`, c.placeholder, true)
      break
    case 'color':
      if (typeof c.default !== 'string' || !/^#[0-9a-f]{6}$/.test(c.default)) out.push(`${at}: default must be a lowercase #rrggbb color`)
      break
  }
  return out
}

const sameValue = (a, b) => a === b || (Number.isNaN(a) && Number.isNaN(b))
