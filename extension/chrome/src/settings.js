// The extension's settings: the master switch, and each feature's on/off and values, in
// chrome.storage.local under one key. Every read goes through the features' schemas (missing values
// get their defaults, the rest is clamped), so a page, a script or an older build that wrote
// something odd can't hand a feature a value it doesn't expect.
//
// Stored shape: { version, enabled, features: { [id]: { enabled, settings: { [key]: value } } } }

import { clampValue, localControls } from './features/schema.js'

export const STORAGE_KEY = 'features'

/** MIGRATIONS[n] turns a version-n value into version n + 1 (0: nothing written by a versioned build). */
export const MIGRATIONS = [
  // 0 → 1: the first shape; nothing was stored before 0.2.0, so it only drops what doesn't belong.
  (raw) => ({ enabled: raw.enabled, features: raw.features }),
]
export const VERSION = MIGRATIONS.length

const ID = /^[a-z][a-z0-9-]{1,31}$/
const isObj = (v) => v != null && typeof v === 'object' && !Array.isArray(v)

/** A stored value brought up to the current version (anything unreadable counts as nothing stored). */
export function migrate(raw, migrations = MIGRATIONS) {
  let data = isObj(raw) ? { ...raw } : {}
  let v = Number.isInteger(data.version) && data.version >= 0 ? data.version : 0
  for (; v < migrations.length; v++) {
    const next = migrations[v](data)
    data = isObj(next) ? { ...next } : {}
  }
  data.version = v
  return data
}

/** A migrated value as the features read it: complete, every value clamped to its control. */
export function normalize(data, features) {
  const stored = isObj(data && data.features) ? data.features : {}
  const out = { version: Number.isInteger(data && data.version) ? data.version : VERSION, enabled: typeof data?.enabled === 'boolean' ? data.enabled : true, features: {} }
  const known = new Set(features.map((f) => f.id))
  // Settings of a feature this build doesn't know (a newer build's, say) are kept as they were.
  for (const [id, v] of Object.entries(stored)) if (ID.test(id) && !known.has(id) && isObj(v)) out.features[id] = v
  for (const def of features) {
    const entry = isObj(stored[def.id]) ? stored[def.id] : {}
    const values = isObj(entry.settings) ? entry.settings : {}
    const settings = {}
    for (const c of localControls(def)) settings[c.key] = Object.hasOwn(values, c.key) ? clampValue(c, values[c.key]) : c.default
    out.features[def.id] = { enabled: typeof entry.enabled === 'boolean' ? entry.enabled : def.defaultEnabled, settings }
  }
  return out
}

/** Everything at its default. */
export const defaults = (features) => normalize({ version: VERSION }, features)

const TYPES = { toggle: 'boolean', select: 'string', number: 'number', text: 'string', color: 'string' }

/**
 * The settings of `features`, kept in step with storage (changes from other pages and scripts come
 * in through chrome.storage.onChanged). `area` and `events` are for tests.
 */
export function createStore(features, { area = globalThis.chrome?.storage?.local, events = globalThis.chrome?.storage?.onChanged, key = STORAGE_KEY } = {}) {
  const byId = new Map(features.map((f) => [f.id, f]))
  const subs = new Set()
  let state = defaults(features)
  let loading = null
  let chain = Promise.resolve()

  function apply(raw) {
    const next = normalize(migrate(raw), features)
    if (JSON.stringify(next) === JSON.stringify(state)) return
    const prev = state
    state = next
    for (const cb of [...subs]) {
      try {
        cb(state, prev)
      } catch (e) {
        console.error('[KCIKTV] settings listener failed', e)
      }
    }
  }

  function load() {
    loading ||= (async () => {
      events?.addListener((changes, areaName) => {
        if ((areaName == null || areaName === 'local') && changes && changes[key]) apply(changes[key].newValue)
      })
      const got = await area.get(key)
      const raw = got[key]
      apply(raw)
      // An older version on disk: written back in the current shape once.
      if (isObj(raw) && (raw.version ?? 0) < VERSION) await area.set({ [key]: normalize(migrate(raw), features) }).catch(() => {})
      return state
    })()
    return loading
  }

  /** Read-modify-write from what is on disk, one at a time, so two pages don't undo each other. */
  function update(change) {
    const run = chain.then(async () => {
      await load()
      const got = await area.get(key)
      const draft = normalize(migrate(got[key]), features)
      change(draft)
      const next = normalize(draft, features)
      await area.set({ [key]: next })
      apply(next)
      return state
    })
    chain = run.catch(() => {})
    return run
  }

  function control(id, k) {
    const def = byId.get(id)
    if (!def) throw new Error(`unknown feature "${id}"`)
    const c = localControls(def).find((x) => x.key === k)
    if (!c) throw new Error(`unknown setting "${id}.${k}"`)
    return c
  }

  return {
    load,
    get state() {
      return state
    },
    /** The master switch ("enabled on kick.com"). */
    master: () => state.enabled,
    /** The feature's own switch (the master one aside). */
    enabled: (id) => !!state.features[id]?.enabled && byId.has(id),
    /** Whether the feature should run now: both switches on. */
    active: (id) => state.enabled && !!state.features[id]?.enabled && byId.has(id),
    values: (id) => ({ ...(state.features[id]?.settings || {}) }),
    value(id, k) {
      control(id, k)
      return state.features[id].settings[k]
    },
    setMaster(on) {
      if (typeof on !== 'boolean') throw new TypeError('master switch takes a boolean')
      return update((d) => (d.enabled = on))
    },
    setEnabled(id, on) {
      if (!byId.has(id)) throw new Error(`unknown feature "${id}"`)
      if (typeof on !== 'boolean') throw new TypeError('feature switch takes a boolean')
      return update((d) => (d.features[id].enabled = on))
    },
    /** Sets one value; a value of the wrong type throws, one out of range is clamped. */
    set(id, k, value) {
      const c = control(id, k)
      if (typeof value !== TYPES[c.type]) throw new TypeError(`${id}.${k} takes a ${TYPES[c.type]}`)
      return update((d) => (d.features[id].settings[k] = clampValue(c, value)))
    },
    /** Everything back to its default (settings of features this build doesn't know included). */
    reset() {
      return update((d) => {
        d.enabled = true
        d.features = {}
      })
    },
    subscribe(cb) {
      subs.add(cb)
      return () => subs.delete(cb)
    },
  }
}
