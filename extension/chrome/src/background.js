// The service worker: runs the messenger engine and serves the kick.com panels over ports.
// A message shows a notification when no panel has its conversation open.

import { Engine } from './engine.js'
import { defaultAvatar, plainText } from './kick.js'

const ports = new Set()
/** Conversations open in a panel (peer identity → count). */
const open = new Map()
/** Panels on screen (port → peer open there, or ''). */
const shown = new Map()

/** Presence follows the panels: on screen when one is, and the chat open there is watched. */
function presenceFromPanels() {
  engine.setPresent(shown.size > 0)
  const peers = [...shown.values()].filter(Boolean)
  engine.watch(peers[peers.length - 1] || null)
}

const engine = new Engine((what) => {
  if (what && what.type === 'message' && !what.message.mine && !open.get(what.peer)) notify(what.peer, what.message)
  if (what && what.type === 'request') notifyRequest(what.peer)
  for (const p of ports) {
    try {
      p.postMessage({ type: 'changed', what })
    } catch {}
  }
  badge()
})

function badge() {
  if (!engine.state) return
  const snap = engine.snapshot()
  // Waiting message requests count too (else nobody would notice them).
  const n = snap.unread + (snap.requests || []).length
  chrome.action.setBadgeText({ text: n ? String(Math.min(n, 99)) : '' })
  chrome.action.setBadgeBackgroundColor({ color: '#53FC18' })
  chrome.action.setBadgeTextColor?.({ color: '#0B0C0E' })
}

// Kick pictures the pages found (lowercased Kick name → https url), kept for the browser session.
const AVATAR_OK = /^https:\/\/(files\.kick\.com|kick\.com\/img)\/[^\s"'<>]{1,400}$/
const avatarUrls = new Map()
const avatarsLoaded = chrome.storage.session
  .get('avatars')
  .then((o) => {
    for (const [k, v] of Object.entries(o.avatars || {})) if (AVATAR_OK.test(v)) avatarUrls.set(k, v)
  })
  .catch(() => {})
function rememberAvatar(name, url) {
  const key = String(name || '').toLowerCase()
  if (!/^[a-z0-9_-]{1,40}$/.test(key) || typeof url !== 'string' || !AVATAR_OK.test(url)) return
  if (avatarUrls.get(key) === url) return
  avatarUrls.delete(key)
  avatarUrls.set(key, url)
  while (avatarUrls.size > 200) avatarUrls.delete(avatarUrls.keys().next().value)
  icons.delete(key)
  chrome.storage.session.set({ avatars: Object.fromEntries(avatarUrls) }).catch(() => {})
}

/** Their picture as a round PNG data URL for the notification (Kick's default one when there is none known). */
const icons = new Map()
async function iconFor(name) {
  const key = String(name || '').toLowerCase()
  if (!key) return 'icons/icon128.png'
  if (icons.has(key)) return icons.get(key)
  await avatarsLoaded
  const url = avatarUrls.get(key) || defaultAvatar(key)
  try {
    const r = await fetch(url, { credentials: 'omit' })
    if (!r.ok) throw new Error()
    const bmp = await createImageBitmap(await r.blob())
    const S = 128
    const cv = new OffscreenCanvas(S, S)
    const g = cv.getContext('2d')
    g.beginPath()
    g.arc(S / 2, S / 2, S / 2, 0, Math.PI * 2)
    g.clip()
    const k = Math.max(S / bmp.width, S / bmp.height)
    g.drawImage(bmp, (S - bmp.width * k) / 2, (S - bmp.height * k) / 2, bmp.width * k, bmp.height * k)
    const bytes = new Uint8Array(await (await cv.convertToBlob({ type: 'image/png' })).arrayBuffer())
    let bin = ''
    for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000))
    const data = 'data:image/png;base64,' + btoa(bin)
    icons.set(key, data)
    while (icons.size > 50) icons.delete(icons.keys().next().value)
    return data
  } catch {
    return 'icons/icon128.png'
  }
}

async function notify(peer, message) {
  // Muted or blocked: nothing shows (the badge still counts it unless muted).
  if (!engine.alerts(peer)) return
  const c = engine.contact(peer)
  const name = c?.kickName || ''
  const opts = {
    type: 'basic',
    iconUrl: await iconFor(name),
    title: name || 'KCIKTV',
    message: plainText(message.text).slice(0, 180),
    silent: !!engine.chatPrefs(peer).noSound,
  }
  chrome.notifications.create('kcm:' + peer, opts, () => {
    // A picture Chrome didn't take: the message still shows, with ours.
    if (chrome.runtime.lastError && opts.iconUrl !== 'icons/icon128.png') {
      chrome.notifications.create('kcm:' + peer, { ...opts, iconUrl: 'icons/icon128.png' })
    }
  })
}

/** Someone new wrote: told once per request (their first held message), nothing of what it says. */
async function notifyRequest(peer) {
  const r = engine.requests().find((x) => x.contact.identity === peer)
  if (!r || r.messages.length !== 1) return
  const name = r.contact.kickName || 'KCIKTV'
  const tr = /^tr\b/i.test(navigator.language || '')
  chrome.notifications.create('kcmreq:' + peer, {
    type: 'basic',
    iconUrl: await iconFor(name),
    title: tr ? 'Mesaj isteği' : 'Message request',
    message: tr ? `${name} sana mesaj isteği gönderdi.` : `${name} sent you a message request.`,
    silent: false,
  })
}

/** `hash` repeats `msg` in the address for a tab that must load first (new, or opened before the
 *  extension (re)loaded, so it has no script to hear the message). */
async function showOnKick(msg, hash) {
  const tabs = await chrome.tabs.query({ url: 'https://kick.com/*' })
  const focused = await chrome.windows.getLastFocused().catch(() => null)
  const tab =
    tabs.find((t) => t.active && focused && t.windowId === focused.id) ||
    tabs.find((t) => t.active) ||
    tabs[0]
  if (!tab) {
    await chrome.tabs.create({ url: 'https://kick.com/#' + hash })
    return
  }
  await chrome.tabs.update(tab.id, { active: true })
  if (tab.windowId != null) await chrome.windows.update(tab.windowId, { focused: true }).catch(() => {})
  try {
    await chrome.tabs.sendMessage(tab.id, msg)
  } catch {
    const url = new URL(tab.url || 'https://kick.com/')
    url.hash = hash
    await chrome.tabs.update(tab.id, { url: url.toString() })
    await chrome.tabs.reload(tab.id)
  }
}

chrome.notifications.onClicked.addListener(async (id) => {
  if (id.startsWith('kcmreq:')) {
    chrome.notifications.clear(id)
    await showOnKick({ type: 'openList' }, 'kciktv-open')
    return
  }
  if (!id.startsWith('kcm:')) return
  const peer = id.slice(4)
  chrome.notifications.clear(id)
  await showOnKick({ type: 'openChat', peer }, 'kciktv-chat=' + peer)
})

chrome.action.onClicked.addListener(async (tab) => {
  if (tab.url && tab.url.startsWith('https://kick.com')) {
    chrome.tabs.sendMessage(tab.id, { type: 'toggle' }).catch(() => {})
  } else {
    chrome.tabs.create({ url: 'https://kick.com/#kciktv-open' })
  }
})

// Wakes the worker now and then: the relays are connected again and what came meanwhile is fetched.
chrome.alarms.create('kcm-tick', { periodInMinutes: 1 })
chrome.alarms.onAlarm.addListener(() =>
  engine.ready.then(() => {
    engine.start()
    engine.tick()
  }),
)

chrome.runtime.onConnect.addListener((port) => {
  if (port.name !== 'kciktv-messenger') return
  ports.add(port)
  const opened = new Set()
  port.onDisconnect.addListener(() => {
    ports.delete(port)
    for (const peer of opened) open.set(peer, Math.max(0, (open.get(peer) || 1) - 1))
    if (shown.delete(port)) engine.ready.then(presenceFromPanels)
  })
  port.onMessage.addListener(async (req) => {
    await engine.ready
    let reply
    try {
      reply = await handle(req, opened, port)
    } catch (e) {
      reply = { error: String(e && e.message ? e.message : e) }
    }
    try {
      port.postMessage({ type: 'reply', id: req.id, reply })
    } catch {}
  })
})

async function handle(req, opened, port) {
  switch (req.type) {
    case 'state':
      return engine.snapshot()
    case 'linkOffer':
      return { offer: engine.linkOffer() }
    case 'unlink':
      await engine.unlink()
      return {}
    case 'find':
      return { contact: await engine.findKickUser(req.kickId, req.bio || null) }
    case 'bio':
      return { ok: engine.checkBio(req.peer, req.bio || ''), contact: engine.contact(req.peer) }
    case 'myCode':
      return { code: engine.myKickCode() }
    case 'shown':
      // The panel (with the chat `peer`, or none) is on screen, or isn't.
      if (req.on) shown.set(port, req.peer || '')
      else shown.delete(port)
      presenceFromPanels()
      return {}
    case 'presence':
      return engine.presenceOf(req.peer)
    case 'createKey':
      engine.createIdentity(req.kick)
      return {}
    case 'exportKey':
      return { text: engine.exportIdentity(req.password) }
    case 'importKey':
      return { identity: await engine.importIdentity(req.text, req.password, req.kick || null) }
    case 'settings':
      return req.set ? engine.setSettings(req.set) : engine.settings()
    case 'contact':
      return { contact: engine.contact(req.peer) }
    case 'open':
      if (req.peer && !opened.has(req.peer)) {
        opened.add(req.peer)
        open.set(req.peer, (open.get(req.peer) || 0) + 1)
      }
      engine.markRead(req.peer)
      return { messages: engine.messages(req.peer), contact: engine.contact(req.peer) }
    case 'messages':
      return { messages: engine.messages(req.peer), contact: engine.contact(req.peer) }
    case 'close':
      if (opened.delete(req.peer)) open.set(req.peer, Math.max(0, (open.get(req.peer) || 1) - 1))
      return {}
    case 'read':
      engine.markRead(req.peer)
      return {}
    case 'send':
      engine.send(req.peer, req.text, req.replyTo || null).catch(() => {})
      return {}
    case 'delete':
      engine.deleteConversation(req.peer)
      return {}
    case 'chatPrefs':
      return { prefs: req.patch ? engine.setChatPrefs(req.peer, req.patch) : engine.chatPrefs(req.peer) }
    case 'block':
      engine.block(req.peer, !!req.on)
      return {}
    case 'clear':
      engine.clearConversation(req.peer)
      return {}
    case 'deleteMessage':
      engine.deleteMessage(req.peer, req.id)
      return {}
    case 'acceptRequest':
      engine.acceptRequest(req.peer)
      return { contact: engine.contact(req.peer) }
    case 'deleteRequest':
      engine.deleteRequest(req.peer)
      return {}
    case 'safety':
      return { code: engine.safetyCode(req.peer) }
    case 'verify':
      engine.setVerified(req.peer, !!req.on)
      return { contact: engine.contact(req.peer) }
    case 'avatar':
      rememberAvatar(req.name, req.url)
      return {}
    case 'newKey':
      return { key: Engine.newKey() }
    case 'contactKey':
      engine.setContactKey(req.peer, req.key ?? null)
      return { contact: engine.contact(req.peer) }
    case 'wins': {
      // The chat windows open in this tab (kept for the session, so a reload brings them back).
      const tab = port.sender && port.sender.tab ? port.sender.tab.id : null
      if (tab == null) return { list: [] }
      const key = 'wins:' + tab
      if (Array.isArray(req.set)) {
        const list = req.set
          .filter((w) => w && typeof w.peer === 'string' && /^[0-9a-f]{64}$/.test(w.peer))
          .slice(0, 8)
          .map((w) => ({ peer: w.peer, min: !!w.min, x: Number.isFinite(w.x) ? Math.round(w.x) : null }))
        await chrome.storage.session.set({ [key]: list })
        return {}
      }
      const got = await chrome.storage.session.get(key)
      return { list: got[key] || [] }
    }
    default:
      return { error: 'unknown request' }
  }
}

engine.ready.then(badge)

// Phone wakes go to the phone's push server (ntfy.sh for most), which turns away any request that
// carries an Origin, as every POST from a browser does: the worker's own requests there go without.
chrome.declarativeNetRequest
  .updateSessionRules({
    removeRuleIds: [1],
    addRules: [
      {
        id: 1,
        priority: 1,
        action: { type: 'modifyHeaders', requestHeaders: [{ header: 'origin', operation: 'remove' }] },
        condition: { requestDomains: ['ntfy.sh'], tabIds: [chrome.tabs.TAB_ID_NONE], resourceTypes: ['xmlhttprequest', 'other'] },
      },
    ],
  })
  .catch(() => {})
chrome.tabs.onRemoved.addListener((tab) => chrome.storage.session.remove('wins:' + tab).catch(() => {}))
