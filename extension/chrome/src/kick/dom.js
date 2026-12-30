// Small DOM helpers for features on kick.com. All of them return (or accept a signal for) their
// undoing, so a feature's ctx can take them back when it stops.

/**
 * Calls `cb(el)` once for each element matching `selector`: those there now and those added later.
 * `attributes`: also look again when an attribute changes (for selectors that test attributes).
 * Returns the stop function.
 */
export function observe(selector, cb, { root = document, signal, attributes = false } = {}) {
  if (signal?.aborted) return () => {}
  const seen = new WeakSet()
  const visit = (el) => {
    if (seen.has(el)) return
    seen.add(el)
    try {
      cb(el)
    } catch (e) {
      console.error('[KCIKTV] observe callback failed', e)
    }
  }
  const scan = (node) => {
    if (node.nodeType === 1 && node.matches(selector)) visit(node)
    if (node.querySelectorAll) for (const el of node.querySelectorAll(selector)) visit(el)
  }
  scan(root)
  const mo = new MutationObserver((records) => {
    for (const r of records) {
      if (r.type === 'attributes') scan(r.target)
      else for (const n of r.addedNodes) if (n.nodeType === 1) scan(n)
    }
  })
  mo.observe(root, { childList: true, subtree: true, attributes })
  const stop = () => {
    mo.disconnect()
    signal?.removeEventListener('abort', stop)
  }
  signal?.addEventListener('abort', stop, { once: true })
  return stop
}

/** The first element matching `selector` once there is one; null on timeout or abort. */
export function waitFor(selector, { root = document, timeout = 10_000, signal } = {}) {
  const now = root.querySelector(selector)
  if (now || signal?.aborted) return Promise.resolve(now || null)
  return new Promise((resolve) => {
    let timer = 0
    let stop = null
    let over = false
    const done = (el) => {
      if (over) return
      over = true
      clearTimeout(timer)
      stop?.()
      signal?.removeEventListener('abort', onAbort)
      resolve(el)
    }
    const onAbort = () => done(null)
    stop = observe(selector, done, { root })
    if (over) stop()
    if (timeout > 0) timer = setTimeout(() => done(null), timeout)
    signal?.addEventListener('abort', onAbort, { once: true })
  })
}

/**
 * An event listener; returns its removal. By default only events the browser made count
 * (`isTrusted`): page scripts can dispatch any event on page elements, and must not be able to
 * drive a feature with them. `trusted: false` only for events that carry no user intent.
 */
export function listen(target, type, fn, { trusted = true, ...opts } = {}) {
  const handler = (e) => {
    if (trusted && !e.isTrusted) return
    fn(e)
  }
  target.addEventListener(type, handler, opts)
  return () => target.removeEventListener(type, handler, opts)
}
