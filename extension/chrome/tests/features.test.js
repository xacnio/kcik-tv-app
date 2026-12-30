// The feature list and its checks, the runner that starts and stops features, and the kick.com
// address reading: offline, no browser.
import { expect, test } from 'bun:test'
import { CONTENT } from '../src/features/content.js'
import { CATEGORIES, FEATURES } from '../src/features/index.js'
import { PANELS } from '../src/features/panels.js'
import { createRunner, createScope } from '../src/features/runner.js'
import { clampValue } from '../src/features/schema.js'
import { validateFeatures } from '../src/features/validate.js'
import { parseRoute } from '../src/kick/route.js'
import { createStore } from '../src/settings.js'
import { pickLang, STRINGS } from '../src/strings.js'

const opts = (extra = {}) => ({ categories: CATEGORIES, strings: STRINGS, ...extra })

/** A valid feature to break one field at a time. */
const sample = (patch = {}) => ({
  id: 'sample',
  category: 'chat',
  name: 'catChat',
  description: 'catChatDesc',
  icon: ['M4 4h16'],
  defaultEnabled: false,
  settings: [
    { type: 'toggle', key: 'on', label: 'on', default: true },
    { type: 'select', key: 'mode', label: 'on', default: 'a', options: [{ value: 'a', label: 'on' }, { value: 'b', label: 'off' }] },
    { type: 'number', key: 'size', label: 'on', default: 14, min: 10, max: 30, step: 1, slider: true },
    { type: 'text', key: 'word', label: 'on', default: '', maxLength: 20 },
    { type: 'color', key: 'tint', label: 'on', default: '#53fc18' },
  ],
  ...patch,
})

test('the shipped features are valid, with their hooks', () => {
  expect(validateFeatures(FEATURES, opts({ hooks: { content: CONTENT, panels: PANELS } }))).toEqual([])
})

test('every language has every string', () => {
  const en = Object.keys(STRINGS.en)
  for (const [lang, table] of Object.entries(STRINGS)) expect([lang, en.filter((k) => !(k in table))]).toEqual([lang, []])
})

test('the language comes from the browser, English otherwise', () => {
  expect(pickLang('tr-TR')).toBe('tr')
  expect(pickLang('TR')).toBe('tr')
  expect(pickLang('de-DE')).toBe('en')
  expect(pickLang(undefined)).toBe('en')
})

test('a sample with every control type passes', () => {
  expect(validateFeatures([sample()], opts())).toEqual([])
})

test('the validator finds duplicate ids, unknown categories and bad definitions', () => {
  const errs = (list) => validateFeatures(list, opts())
  expect(errs([sample(), sample()]).some((e) => e.includes('duplicate id'))).toBe(true)
  expect(errs([sample({ category: 'about' })]).some((e) => e.includes('unknown category'))).toBe(true)
  expect(errs([sample({ id: 'Bad Id' })]).some((e) => e.includes('id must match'))).toBe(true)
  expect(errs([sample({ name: 'noSuchString' })]).some((e) => e.includes('"noSuchString" missing'))).toBe(true)
  expect(errs([sample({ icon: '<script>' })]).some((e) => e.includes('icon'))).toBe(true)
  expect(errs([sample({ defaultEnabled: 'yes' })]).some((e) => e.includes('defaultEnabled'))).toBe(true)
  expect(errs([sample({ settings: [{ type: 'slider', key: 'x', label: 'on', default: 1 }] })]).some((e) => e.includes('unknown type'))).toBe(true)
})

test('the validator checks defaults against their own schema', () => {
  const one = (c) => validateFeatures([sample({ settings: [c] })], opts())
  expect(one({ type: 'toggle', key: 'a', label: 'on', default: 'true' })).not.toEqual([])
  expect(one({ type: 'select', key: 'a', label: 'on', default: 'z', options: [{ value: 'a', label: 'on' }] })).not.toEqual([])
  expect(one({ type: 'select', key: 'a', label: 'on', default: 'a', options: [{ value: 'a', label: 'on' }, { value: 'a', label: 'on' }] })).not.toEqual([])
  expect(one({ type: 'number', key: 'a', label: 'on', default: 50, min: 0, max: 10 })).not.toEqual([])
  expect(one({ type: 'number', key: 'a', label: 'on', default: 5, min: 10, max: 0 })).not.toEqual([])
  expect(one({ type: 'number', key: 'a', label: 'on', default: 3, min: 0, max: 10, step: 2 })).not.toEqual([])
  expect(one({ type: 'text', key: 'a', label: 'on', default: 'x' })).not.toEqual([])
  expect(one({ type: 'text', key: 'a', label: 'on', default: 'too long', maxLength: 3 })).not.toEqual([])
  expect(one({ type: 'color', key: 'a', label: 'on', default: 'green' })).not.toEqual([])
  expect(one({ type: 'toggle', key: 'a', label: 'on', default: true, store: 'cloud' })).not.toEqual([])
  const dup = validateFeatures([sample({ settings: [sample().settings[0], sample().settings[0]] })], opts())
  expect(dup.some((e) => e.includes('duplicate key'))).toBe(true)
})

test('hooks must belong to a known feature', () => {
  expect(validateFeatures([sample()], opts({ hooks: { content: { ghost: () => {} } } })).some((e) => e.includes('unknown feature "ghost"'))).toBe(true)
  expect(validateFeatures([sample()], opts({ hooks: { content: { sample: 'nope' } } })).some((e) => e.includes('must be a function'))).toBe(true)
})

test('values are clamped to their control', () => {
  const [toggle, select, num, text, color] = sample().settings
  expect(clampValue(toggle, 'yes')).toBe(true)
  expect(clampValue(toggle, false)).toBe(false)
  expect(clampValue(select, 'b')).toBe('b')
  expect(clampValue(select, 'c')).toBe('a')
  expect(clampValue(num, 99)).toBe(30)
  expect(clampValue(num, -5)).toBe(10)
  expect(clampValue(num, 14.6)).toBe(15)
  expect(clampValue(num, '12')).toBe(12)
  expect(clampValue(num, NaN)).toBe(14)
  expect(clampValue({ ...num, min: 0, max: 1, step: 0.1, default: 0.5 }, 0.3000001)).toBe(0.3)
  expect(clampValue(text, 'a\nb' + 'x'.repeat(40))).toBe('ab' + 'x'.repeat(18))
  expect(clampValue(text, 5)).toBe('')
  expect(clampValue(color, '#ABCDEF')).toBe('#abcdef')
  expect(clampValue(color, 'red')).toBe('#53fc18')
})

// ---- the runner

function memoryStore(features) {
  const data = {}
  const listeners = new Set()
  const area = {
    get: async (k) => ({ [k]: structuredClone(data[k]) }),
    set: async (o) => {
      Object.assign(data, structuredClone(o))
      for (const l of listeners) l(Object.fromEntries(Object.entries(o).map(([k, v]) => [k, { newValue: v }])), 'local')
    },
  }
  return createStore(features, { area, events: { addListener: (l) => listeners.add(l) } })
}

test('features start and stop with their switch and the master switch', async () => {
  const feats = [sample({ id: 'one', defaultEnabled: true }), sample({ id: 'two', defaultEnabled: false })]
  const store = memoryStore(feats)
  await store.load()
  const log = []
  const hook = (id) => (ctx) => {
    log.push('start ' + id)
    ctx.onCleanup(() => log.push('cleanup ' + id))
    return () => log.push('stop ' + id)
  }
  const runner = createRunner({ features: feats, hooks: { one: hook('one'), two: hook('two') }, store })
  store.subscribe(() => runner.sync())
  runner.sync()
  expect(log).toEqual(['start one'])
  await store.setEnabled('two', true)
  expect(log).toEqual(['start one', 'start two'])
  log.length = 0
  await store.setMaster(false)
  // The returned cleanup runs first, then what the ctx collected.
  expect(log).toEqual(['stop one', 'cleanup one', 'stop two', 'cleanup two'])
  expect(runner.isRunning('one')).toBe(false)
  log.length = 0
  await store.setMaster(true)
  expect(log).toEqual(['start one', 'start two'])
})

test('a setting change restarts a feature, or tells a live one', async () => {
  const feats = [sample({ id: 'plain', defaultEnabled: true }), sample({ id: 'live', defaultEnabled: true, live: true })]
  const store = memoryStore(feats)
  await store.load()
  const log = []
  const runner = createRunner({
    features: feats,
    store,
    hooks: {
      plain: (ctx) => (log.push('start plain ' + ctx.settings().size), () => log.push('stop plain')),
      live: (ctx) => {
        log.push('start live')
        ctx.onSettings((v) => log.push('live size ' + v.size))
      },
    },
  })
  store.subscribe(() => runner.sync())
  runner.sync()
  log.length = 0
  await store.set('plain', 'size', 20)
  expect(log).toEqual(['stop plain', 'start plain 20'])
  log.length = 0
  await store.set('live', 'size', 99)
  expect(log).toEqual(['live size 30'])
})

test('a failing hook is reported and the others still run', async () => {
  const feats = [sample({ id: 'bad', defaultEnabled: true }), sample({ id: 'good', defaultEnabled: true })]
  const store = memoryStore(feats)
  await store.load()
  const err = console.error
  console.error = () => {}
  try {
    const runner = createRunner({ features: feats, store, hooks: { bad: () => { throw new Error('boom') }, good: () => {} } })
    runner.sync()
    expect(runner.isRunning('bad')).toBe(false)
    expect(runner.isRunning('good')).toBe(true)
  } finally {
    console.error = err
  }
})

test('`allowed` starts and stops features as the page changes', async () => {
  const feats = [sample({ id: 'chan', defaultEnabled: true, match: (r) => r.kind === 'channel' })]
  const store = memoryStore(feats)
  await store.load()
  let route = parseRoute('https://kick.com/')
  const runner = createRunner({ features: feats, store, hooks: { chan: () => {} }, allowed: (d) => d.match(route) })
  runner.sync()
  expect(runner.isRunning('chan')).toBe(false)
  route = parseRoute('https://kick.com/somebody')
  runner.sync()
  expect(runner.isRunning('chan')).toBe(true)
  route = parseRoute('https://kick.com/browse')
  runner.sync()
  expect(runner.isRunning('chan')).toBe(false)
})

test('a scope runs its cleanups once, newest first, and late ones at once', () => {
  const s = createScope()
  const log = []
  s.add(() => log.push(1))
  s.add(() => log.push(2))
  s.dispose()
  s.dispose()
  expect(log).toEqual([2, 1])
  expect(s.signal.aborted).toBe(true)
  s.add(() => log.push(3))
  expect(log).toEqual([2, 1, 3])
})

test('kick.com addresses are read without the DOM', () => {
  expect(parseRoute('https://kick.com/').kind).toBe('home')
  expect(parseRoute('https://kick.com/Eddie').channel).toBe('Eddie')
  expect(parseRoute('https://kick.com/some-one/videos').kind).toBe('channel')
  expect(parseRoute('https://kick.com/category/just-chatting').kind).toBe('category')
  expect(parseRoute('https://kick.com/video/abc').kind).toBe('video')
  expect(parseRoute('https://kick.com/browse').channel).toBe(null)
  const p = parseRoute('https://kick.com/popout/streamer/chat')
  expect([p.kind, p.channel]).toEqual(['popout', 'streamer'])
})
