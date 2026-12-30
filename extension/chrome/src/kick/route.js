// Where the tab is on kick.com, read from the address alone (no DOM guesses), and word when that
// changes. Kick is a single-page app: it moves with history.pushState, which this script's world
// can't see being called, so the change is caught from the Navigation API's events (DOM events,
// seen in every world), popstate, and a slow poll for anything those miss.

/** First path segments that are kick.com's own pages, not channels. */
export const RESERVED = new Set(['', 'browse', 'categories', 'category', 'following', 'search', 'video', 'videos', 'clips', 'clip', 'dashboard', 'settings', 'subscriptions', 'messages', 'transactions', 'terms-of-service', 'privacy-policy', 'community-guidelines', 'popout'])

/** The channel a path is on (as written in the address), or null. */
export function pageChannel(pathname = location.pathname) {
  const seg = String(pathname).split('/')[1] || ''
  return RESERVED.has(seg.toLowerCase()) || !/^[A-Za-z0-9_-]{2,}$/.test(seg) ? null : seg
}

/**
 * A kick.com address as features read it.
 * kind: 'home' | 'channel' | 'video' | 'clip' | 'category' | 'popout' | 'other'
 * channel: the channel page's name (null off one); for a popout, the popped-out channel.
 */
export function parseRoute(href) {
  const u = new URL(href)
  const segments = u.pathname.split('/').filter(Boolean)
  const first = (segments[0] || '').toLowerCase()
  let kind = 'other'
  let channel = pageChannel(u.pathname)
  if (!segments.length) kind = 'home'
  else if (channel) kind = 'channel'
  else if (first === 'video' || first === 'videos') kind = 'video'
  else if (first === 'clip' || first === 'clips') kind = 'clip'
  else if (first === 'category' || first === 'categories') kind = 'category'
  else if (first === 'popout') {
    kind = 'popout'
    channel = /^[A-Za-z0-9_-]{2,}$/.test(segments[1] || '') ? segments[1] : null
  }
  return { href: u.href, path: u.pathname, search: u.search, segments, kind, channel }
}

/** Two addresses are the same page when only the hash differs. */
const pageKey = (href) => String(href).split('#')[0]

/** Calls `onChange(route)` whenever the page's address changes; returns the stop function. */
export function watchRoute(onChange, { interval = 1000 } = {}) {
  let last = pageKey(location.href)
  let queued = false
  const check = () => {
    queued = false
    const key = pageKey(location.href)
    if (key === last) return
    last = key
    onChange(parseRoute(location.href))
  }
  // Events only prompt a look at location: a page dispatching fake ones changes nothing.
  const soon = () => {
    if (queued) return
    queued = true
    setTimeout(check, 0)
  }
  const nav = globalThis.navigation
  nav?.addEventListener?.('currententrychange', soon)
  addEventListener('popstate', soon)
  const timer = setInterval(check, interval)
  return () => {
    nav?.removeEventListener?.('currententrychange', soon)
    removeEventListener('popstate', soon)
    clearInterval(timer)
  }
}
