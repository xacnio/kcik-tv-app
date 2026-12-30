// The service worker: keeps the settings, starts and stops each feature's worker side as they say,
// and answers the extension's own pages (the popup, the options page, the hub frame on kick.com).
// The features' worker code lives in src/features/<id>/background.js.

import { BACKGROUND, WORKER } from './features/background.js'
import { CATEGORIES, FEATURES, featureById } from './features/index.js'
import { createRunner } from './features/runner.js'
import { bridgedControls, clampValue } from './features/schema.js'
import { validateFeatures } from './features/validate.js'
import { createStore } from './settings.js'
import { STRINGS } from './strings.js'

for (const p of validateFeatures(FEATURES, { categories: CATEGORIES, strings: STRINGS, hooks: { background: BACKGROUND } })) console.error('[KCIKTV]', p)

const store = createStore(FEATURES)
const runner = createRunner({ features: FEATURES, hooks: BACKGROUND, store })
store
  .load()
  .then(() => {
    runner.sync()
    store.subscribe(() => runner.sync())
  })
  .catch((e) => console.error('[KCIKTV] settings not loaded', e))

// ---- the extension's pages

const PAGES = chrome.runtime.getURL('')
/** This extension's own pages only: not its kick.com script (whose sender url is kick.com's). */
const fromPage = (s) => !!s && s.id === chrome.runtime.id && typeof s.url === 'string' && s.url.startsWith(PAGES)

chrome.runtime.onMessage.addListener((req, sender, reply) => {
  if (!req || typeof req !== 'object' || typeof req.kcx !== 'string' || !fromPage(sender)) return false
  answer(req).then(reply, (e) => reply({ error: String((e && e.message) || e) }))
  return true
})

async function answer(req) {
  await store.load()
  const id = typeof req.feature === 'string' && Object.hasOwn(WORKER, req.feature) ? req.feature : null
  const mod = id ? WORKER[id] : null
  switch (req.kcx) {
    case 'status': {
      // Counts for the popup, from the features that run.
      const features = {}
      for (const [fid, m] of Object.entries(WORKER)) {
        if (typeof m.status === 'function' && store.active(fid)) features[fid] = await m.status().catch(() => null)
      }
      return { features }
    }
    case 'bridgeGet':
      return mod && mod.bridge ? mod.bridge.get() : { error: 'no bridge' }
    case 'bridgeSet': {
      // Checked against the definition here: the feature's own code only gets values that fit.
      const control = id && mod.bridge ? bridgedControls(featureById(id)).find((c) => c.key === req.key) : null
      if (!control) return { error: 'unknown setting' }
      return mod.bridge.set(control.key, clampValue(control, req.value))
    }
    case 'command': {
      const fn = mod && mod.commands && Object.hasOwn(mod.commands, req.name) ? mod.commands[req.name] : null
      if (typeof fn !== 'function') return { error: 'unknown command' }
      if (!store.active(id)) return { error: 'feature off' }
      return { result: (await fn()) ?? null }
    }
    default:
      return { error: 'unknown request' }
  }
}
