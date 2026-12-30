// Starts and stops features in one context (the kick.com script or the worker) as the settings say.
// A hook gets a ctx and returns its cleanup; whatever it registers through the ctx is undone with it.

const report = (id, e) => console.error(`[KCIKTV] feature "${id}" failed`, e)

/** Cleanups run newest first, once; one added after disposal runs at once. */
export function createScope() {
  const fns = []
  const ac = new AbortController()
  const run = (fn) => {
    try {
      fn()
    } catch (e) {
      console.error('[KCIKTV] cleanup failed', e)
    }
  }
  return {
    signal: ac.signal,
    get disposed() {
      return ac.signal.aborted
    },
    add(fn) {
      if (typeof fn !== 'function') return fn
      if (ac.signal.aborted) run(fn)
      else fns.push(fn)
      return fn
    },
    dispose() {
      if (ac.signal.aborted) return
      ac.abort()
      while (fns.length) run(fns.pop())
    },
  }
}

/**
 * @param {object} o
 * @param {object[]} o.features  definitions
 * @param {Record<string, Function>} o.hooks  feature id → this context's hook
 * @param {ReturnType<import('../settings.js').createStore>} o.store
 * @param {(def: object, scope: ReturnType<typeof createScope>) => object} [o.context]  extra ctx members
 * @param {(def: object) => boolean} [o.allowed]  more conditions (the page the tab is on, say)
 */
export function createRunner({ features, hooks, store, context = () => ({}), allowed = () => true }) {
  const running = new Map()

  function start(def) {
    const scope = createScope()
    const listeners = new Set()
    const entry = { scope, listeners, values: JSON.stringify(store.values(def.id)) }
    running.set(def.id, entry)
    const ctx = {
      ...context(def, scope),
      id: def.id,
      feature: def,
      signal: scope.signal,
      settings: () => store.values(def.id),
      /** For `live` features: called with the new values instead of a restart. */
      onSettings(cb) {
        listeners.add(cb)
        scope.add(() => listeners.delete(cb))
      },
      onCleanup: (fn) => scope.add(fn),
    }
    try {
      const out = hooks[def.id](ctx)
      if (out && typeof out.then === 'function') out.then((fn) => scope.add(fn), (e) => (report(def.id, e), stop(def.id)))
      else scope.add(out)
    } catch (e) {
      report(def.id, e)
      stop(def.id)
    }
  }

  function stop(id) {
    const r = running.get(id)
    if (!r) return
    running.delete(id)
    r.scope.dispose()
  }

  /** Brings every feature in line with the settings (and `allowed`): call on any change. */
  function sync() {
    for (const def of features) {
      if (typeof hooks[def.id] !== 'function') continue
      const want = store.active(def.id) && allowed(def)
      const r = running.get(def.id)
      if (!want) {
        stop(def.id)
        continue
      }
      if (!r) {
        start(def)
        continue
      }
      const values = JSON.stringify(store.values(def.id))
      if (values === r.values) continue
      r.values = values
      if (def.live) {
        for (const cb of [...r.listeners]) {
          try {
            cb(store.values(def.id))
          } catch (e) {
            report(def.id, e)
          }
        }
      } else {
        stop(def.id)
        start(def)
      }
    }
  }

  return {
    sync,
    stop,
    stopAll: () => [...running.keys()].forEach(stop),
    isRunning: (id) => running.has(id),
  }
}
