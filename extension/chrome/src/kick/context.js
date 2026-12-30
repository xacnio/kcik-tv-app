// What a feature's content hook gets on kick.com, besides the runner's basics (id, settings,
// onSettings, onCleanup, signal). Everything registered here is undone when the feature stops.
//
// Rules for features: nothing interactive that touches secrets goes in the page (use an extension
// frame, like the messenger); listeners on page elements go through `on` (real events only); never
// act on window.postMessage from the page.

import { T } from '../strings.js'
import { listen, observe, waitFor } from './dom.js'
import { injectStyle } from './style.js'

/** `route`: { current, subs } kept by the content script. */
export function contentContext(route) {
  return (def, scope) => ({
    t: T,
    /** The current page (see parseRoute). */
    route: () => route.current,
    /** Called with the new route when the page changes (Kick moves without reloading). */
    onRoute(cb) {
      route.subs.add(cb)
      scope.add(() => route.subs.delete(cb))
    },
    observe: (selector, cb, opts = {}) => scope.add(observe(selector, cb, { ...opts, signal: scope.signal })),
    waitFor: (selector, opts = {}) => waitFor(selector, { ...opts, signal: scope.signal }),
    css: (text) => scope.add(injectStyle(text, { id: def.id })),
    on: (target, type, fn, opts) => scope.add(listen(target, type, fn, opts)),
    interval(fn, ms) {
      const t = setInterval(fn, ms)
      scope.add(() => clearInterval(t))
      return t
    },
    timeout(fn, ms) {
      const t = setTimeout(fn, ms)
      scope.add(() => clearTimeout(t))
      return t
    },
  })
}
