// The worker's side of each feature, by feature id. A module's default export is its background
// hook; it may also export:
//   bridge   { get() → { available, values }, set(key, value) } for the settings its definition
//            marks `store: 'bridge'` (values it keeps itself)
//   status() → small JSON for the popup (counts and the like)
//   commands { name: () => any } the extension's pages may run

import * as messenger from './messenger/background.js'

export const WORKER = { messenger }
export const BACKGROUND = Object.fromEntries(Object.entries(WORKER).map(([id, m]) => [id, m.default]))
