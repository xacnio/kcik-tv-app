// Page world: kick.com's own fetch (signed by its bot check) for when the panel's is turned away.
// Only kick.com API paths and a channel's public emote list, only GET, only JSON back.
window.addEventListener('message', async (e) => {
  if (e.source !== window || !e.data || typeof e.data.kcmFetch !== 'string') return
  const { kcmFetch: id, url } = e.data
  let body = null
  if (url === '/api/v1/user') {
    // The signed-in account, asked the way kick.com asks it (its session cookie as the bearer).
    // Only the id and the name leave this page world; the token never does.
    try {
      const m = document.cookie.match(/(?:^|;\s*)session_token=([^;]+)/)
      const headers = { Accept: 'application/json' }
      if (m) headers.Authorization = 'Bearer ' + decodeURIComponent(m[1])
      const r = await fetch(url, { credentials: 'include', headers })
      if (r.ok) {
        const d = await r.json()
        if (d && d.id) body = { id: d.id, username: d.username || '' }
      }
    } catch {}
  } else if (typeof url === 'string' && (url.startsWith('/api/v2/channels/') || /^\/emotes\/[A-Za-z0-9_-]{1,40}$/.test(url))) {
    try {
      const r = await fetch(url, { credentials: 'include', headers: { Accept: 'application/json' } })
      if (r.ok) body = await r.json()
    } catch {}
  }
  window.postMessage({ kcmReply: id, body }, location.origin)
})
