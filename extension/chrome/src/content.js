// The kick.com script: reads the settings, follows the page as Kick moves around (it is a
// single-page app), and starts or stops each feature's kick.com side to match. The features' code
// lives in src/features/<id>/content.js; the helpers they get are in src/kick/.

import { CONTENT } from './features/content.js'
import { FEATURES } from './features/index.js'
import { createRunner } from './features/runner.js'
import { contentContext } from './kick/context.js'
import { parseRoute, watchRoute } from './kick/route.js'
import { createStore } from './settings.js'

const route = { current: parseRoute(location.href), subs: new Set() }
const store = createStore(FEATURES)
const runner = createRunner({
  features: FEATURES,
  hooks: CONTENT,
  store,
  context: contentContext(route),
  // A feature may ask for some pages only (`match(route)`); it starts and stops as the tab moves.
  allowed: (def) => !def.match || !!def.match(route.current),
})

let stopRoute = null
function onRoute(r) {
  // The extension was reloaded or removed: this copy takes everything of its own away.
  if (!chrome.runtime?.id) {
    stopRoute?.()
    runner.stopAll()
    return
  }
  route.current = r
  for (const cb of [...route.subs]) {
    try {
      cb(r)
    } catch (e) {
      console.error('[KCIKTV] route listener failed', e)
    }
  }
  runner.sync()
}

store
  .load()
  .then(() => {
    runner.sync()
    store.subscribe(() => runner.sync())
    stopRoute = watchRoute(onRoute)
  })
  .catch((e) => console.error('[KCIKTV] settings not loaded', e))
