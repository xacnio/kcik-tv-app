// The settings store against an in-memory chrome.storage: defaults, clamping, migration, events.
import { expect, test } from 'bun:test'
import { FEATURES } from '../src/features/index.js'
import { createStore, defaults, migrate, normalize, STORAGE_KEY, VERSION } from '../src/settings.js'

const feature = {
  id: 'demo',
  category: 'chat',
  name: 'catChat',
  description: 'catChatDesc',
  icon: ['M4 4h16'],
  defaultEnabled: false,
  settings: [
    { type: 'toggle', key: 'flag', label: 'on', default: true },
    { type: 'number', key: 'size', label: 'on', default: 14, min: 10, max: 30, step: 2 },
    { type: 'select', key: 'mode', label: 'on', default: 'a', options: [{ value: 'a', label: 'on' }, { value: 'b', label: 'off' }] },
    { type: 'text', key: 'word', label: 'on', default: 'hi', maxLength: 5 },
    { type: 'color', key: 'tint', label: 'on', default: '#112233' },
    { type: 'toggle', key: 'remote', label: 'on', default: true, store: 'bridge' },
  ],
}
const feats = [feature]

function memory(initial) {
  const data = initial ? { [STORAGE_KEY]: structuredClone(initial) } : {}
  const listeners = new Set()
  const writes = []
  return {
    data,
    writes,
    listeners,
    area: {
      get: async (k) => ({ [k]: structuredClone(data[k]) }),
      set: async (o) => {
        writes.push(structuredClone(o))
        Object.assign(data, structuredClone(o))
        for (const l of listeners) l(Object.fromEntries(Object.entries(o).map(([k, v]) => [k, { newValue: v }])), 'local')
      },
    },
    events: { addListener: (l) => listeners.add(l) },
  }
}

test('defaults come from the schema (bridged values stay out)', () => {
  const d = defaults(feats)
  expect(d).toEqual({ version: VERSION, enabled: true, features: { demo: { enabled: false, settings: { flag: true, size: 14, mode: 'a', word: 'hi', tint: '#112233' } } } })
})

test('the shipped defaults keep the messenger on, with its own two settings', () => {
  const m = defaults(FEATURES).features.messenger
  expect(m).toEqual({ enabled: true, settings: { profileButtons: true, notifications: true } })
})

test('stored values are clamped on read', () => {
  const n = normalize(migrate({ version: 1, enabled: 'yes', features: { demo: { enabled: 1, settings: { flag: 'no', size: 31, mode: 'z', word: 'toolong', tint: 'red', extra: 5 } } } }), feats)
  expect(n.enabled).toBe(true)
  expect(n.features.demo).toEqual({ enabled: false, settings: { flag: true, size: 30, mode: 'a', word: 'toolo', tint: '#112233' } })
})

test('junk in storage reads as defaults', () => {
  for (const junk of [null, 'x', 42, [], { features: 'x' }, { features: { demo: [] } }]) {
    expect(normalize(migrate(junk), feats)).toEqual(defaults(feats))
  }
})

test("a feature this build doesn't know keeps its settings; odd ids don't get in", () => {
  const n = normalize(migrate({ version: 1, features: { later: { enabled: true, settings: { a: 1 } }, __proto__x: {}, 'Bad Id': {} } }), feats)
  expect(n.features.later).toEqual({ enabled: true, settings: { a: 1 } })
  expect(Object.keys(n.features).sort()).toEqual(['demo', 'later'])
})

test('migrations run in order from the stored version', () => {
  const steps = [(r) => ({ ...r, a: 1 }), (r) => ({ ...r, b: r.a + 1 }), (r) => ({ ...r, c: r.b + 1 })]
  expect(migrate({}, steps)).toEqual({ a: 1, b: 2, c: 3, version: 3 })
  expect(migrate({ version: 1, a: 10 }, steps)).toEqual({ version: 3, a: 10, b: 11, c: 12 })
  expect(migrate({ version: 3, a: 0 }, steps)).toEqual({ version: 3, a: 0 })
  // A newer build's value: left as it is (normalize keeps what it understands).
  expect(migrate({ version: 9, z: 1 }, steps)).toEqual({ version: 9, z: 1 })
  expect(migrate({ version: -1 }, steps).version).toBe(3)
})

test('an unversioned value is migrated and written back once', async () => {
  const m = memory({ enabled: false, features: { demo: { enabled: true, settings: { size: 20 } } }, stray: 1 })
  const store = createStore(feats, m)
  await store.load()
  expect(store.master()).toBe(false)
  expect(store.value('demo', 'size')).toBe(20)
  expect(m.writes.length).toBe(1)
  expect(m.data[STORAGE_KEY].version).toBe(VERSION)
  expect('stray' in m.data[STORAGE_KEY]).toBe(false)
})

test('get and set are typed and clamped', async () => {
  const m = memory()
  const store = createStore(feats, m)
  await store.load()
  expect(store.active('demo')).toBe(false)
  await store.setEnabled('demo', true)
  expect(store.active('demo')).toBe(true)
  await store.set('demo', 'size', 99)
  expect(store.value('demo', 'size')).toBe(30)
  await store.set('demo', 'size', 15)
  expect(store.value('demo', 'size')).toBe(16)
  await store.set('demo', 'tint', '#AABBCC')
  expect(store.values('demo').tint).toBe('#aabbcc')
  expect(() => store.set('demo', 'flag', 'yes')).toThrow(TypeError)
  expect(() => store.set('demo', 'nope', 1)).toThrow()
  expect(() => store.set('demo', 'remote', false)).toThrow()
  expect(() => store.setEnabled('ghost', true)).toThrow()
  expect(() => store.setMaster(1)).toThrow(TypeError)
  expect(m.data[STORAGE_KEY].features.demo.settings.size).toBe(16)
})

test('the master switch turns every feature inactive without losing their switches', async () => {
  const store = createStore(feats, memory({ version: 1, features: { demo: { enabled: true } } }))
  await store.load()
  expect(store.active('demo')).toBe(true)
  await store.setMaster(false)
  expect(store.active('demo')).toBe(false)
  expect(store.enabled('demo')).toBe(true)
})

test('subscribers hear changes made elsewhere, once', async () => {
  const m = memory()
  const store = createStore(feats, m)
  await store.load()
  const seen = []
  store.subscribe((s, prev) => seen.push([prev.features.demo.settings.word, s.features.demo.settings.word]))
  // Another page writes (and the change event comes here).
  const other = createStore(feats, m)
  await other.set('demo', 'word', 'yo')
  expect(seen).toEqual([['hi', 'yo']])
  expect(store.value('demo', 'word')).toBe('yo')
})

test('reset puts everything back, unknown features included', async () => {
  const m = memory({ version: 1, enabled: false, features: { demo: { enabled: true, settings: { size: 30 } }, later: { enabled: true } } })
  const store = createStore(feats, m)
  await store.load()
  await store.reset()
  expect(store.state).toEqual(defaults(feats))
  expect(m.data[STORAGE_KEY]).toEqual(defaults(feats))
})

test('writes in a row all land', async () => {
  const store = createStore(feats, memory())
  await store.load()
  await Promise.all([store.set('demo', 'word', 'a'), store.set('demo', 'size', 20), store.setEnabled('demo', true), store.set('demo', 'mode', 'b')])
  expect(store.state.features.demo).toEqual({ enabled: true, settings: { flag: true, size: 20, mode: 'b', word: 'a', tint: '#112233' } })
})
