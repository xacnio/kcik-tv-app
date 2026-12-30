// The toolbar popup: the whole settings view (the same one the hub on kick.com shows). Its
// messenger entry opens the conversations on kick.com.

import { FEATURES } from './features/index.js'
import { askWorker, el, setupPage, t } from './pages/common.js'
import { createSettingsView, SETTINGS_CSS } from './pages/settings-view.js'
import { createStore } from './settings.js'

const view = createSettingsView({
  store: createStore(FEATURES),
  ask: askWorker,
  openMessenger: async () => {
    await askWorker({ kcx: 'command', feature: 'messenger', name: 'open' })
    window.close()
  },
})

// Chrome caps a popup at 800x600: a fixed size, the view scrolls inside.
const CSS = `
html, body { margin: 0; padding: 0; background: #0B0C0E; color-scheme: dark; }
body { width: 380px; height: 560px; overflow: hidden; }
`

setupPage(t('appName'))
document.head.append(el('style', {}, CSS + SETTINGS_CSS))
document.body.append(view.root)
