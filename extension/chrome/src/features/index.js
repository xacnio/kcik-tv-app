// The feature list: what the menus show and the runners start. A definition is plain data (no
// side effects, no hooks), so every page can import it. Its hooks live next to it (content.js,
// background.js, panel.js) and are joined per context in ./content.js, ./background.js and
// ./panels.js: the kick.com script never bundles the worker's code, nor the reverse.

import { ICONS } from '../icons.js'
import messenger from './messenger/index.js'

/** The groups the menus show, in order. */
export const CATEGORIES = [
  { id: 'general', name: 'catGeneral', desc: 'catGeneralDesc', icon: ICONS.general },
  { id: 'chat', name: 'catChat', desc: 'catChatDesc', icon: ICONS.chat },
  { id: 'player', name: 'catPlayer', desc: 'catPlayerDesc', icon: ICONS.player },
  { id: 'interface', name: 'catInterface', desc: 'catInterfaceDesc', icon: ICONS.interface },
  { id: 'messenger', name: 'catMessenger', desc: 'catMessengerDesc', icon: ICONS.messenger },
]

export const FEATURES = [messenger]

export const featureById = (id) => FEATURES.find((f) => f.id === id) || null
export const featuresIn = (category) => FEATURES.filter((f) => f.category === category)
