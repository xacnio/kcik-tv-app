// Page world: kick.com's own fetch (signed by its bot check) for when the worker's is turned away.
// Only a channel's public profile and emote list, only GET, only JSON back. Page scripts can answer
// in its place, so what comes back is used for pictures and emotes only.
window.addEventListener('message', async (e) => {
  if (e.source !== window || !e.data || typeof e.data.kcmFetch !== 'string') return
  const { kcmFetch: id, url } = e.data
  let body = null
  if (typeof url === 'string' && /^\/(api\/v2\/channels\/[a-z0-9_-]{1,40}|emotes\/[A-Za-z0-9_-]{1,40})$/.test(url)) {
    try {
      const r = await fetch(url, { credentials: 'include', headers: { Accept: 'application/json' } })
      if (r.ok) body = await r.json()
    } catch {}
  }
  window.postMessage({ kcmReply: id, body }, location.origin)
})
