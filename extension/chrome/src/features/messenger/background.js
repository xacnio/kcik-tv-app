// The messenger's worker side: runs the engine and serves the panels over ports. The panels are
// extension pages framed on kick.com (the page can't read or type into them); the kick.com script
// only places those frames and the buttons, and gets the little it needs for that.
// A message shows a notification when no panel has its conversation open.
//
// The listeners below are registered when the worker loads (Chrome only wakes a worker for
// listeners added then); while the feature is off they stay, but the relays are closed, nothing
// notifies and the badge is clear.

import { DEFAULT_RELAYS, Engine } from '../../engine.js'
import { defaultAvatar, plainText } from '../../kick.js'
import { kickIdOk, kickNameOk, MAX_TEXT_CHARS, textChars } from '../../proto.js'

/** The feature runs (both switches on); set by the hook below. */
let on = false
/** The feature's own settings (profileButtons, notifications). */
let prefs = { notifications: true }

/** Ports of the panels and chat windows (extension pages). */
const uiPorts = new Set()
/** The kick.com script of each tab (tab id → port). */
const tabPorts = new Map()
/** Frames a kick.com script made (token → { tab, init, port, queue }). */
const frames = new Map()
/** Frames that said hello before their tab's script registered them (token → port). */
const early = new Map()
/** Conversations open in a window (peer identity → count). */
const open = new Map()
/** Tabs with a panel or window on screen (tab port → peer open there, or ''). */
const shown = new Map()

/** Presence follows the panels: on screen when one is, and the chat open there is watched. */
function presenceFromPanels() {
  engine.setPresent(shown.size > 0)
  const peers = [...shown.values()].filter(Boolean)
  engine.watch(peers[peers.length - 1] || null)
}

const engine = new Engine((what) => {
  const alert = on && prefs.notifications !== false
  if (alert && what && what.type === 'message' && !what.message.mine && !open.get(what.peer)) notify(what.peer, what.message)
  if (alert && what && what.type === 'request') notifyRequest(what.peer, !!what.proven)
  // Held: their Kick bio is read (proven, they come in or show as a request).
  if (on && what && what.type === 'request' && !what.proven) checkBioOf(what.peer, true)
  // Linked (or a new key): the own bio is read straight away.
  if (on && what === 'linked') readOwnBio(true)
  for (const p of uiPorts) {
    try {
      p.postMessage({ type: 'changed', what })
    } catch {}
  }
  badge()
})

/** What a kick.com script may know: the count on its buttons, and whose channel is one's own. */
function tabInfo() {
  const snap = engine.snapshot()
  const reqs = (snap.requests || []).length
  return { n: snap.unread + reqs, reqs, linked: !!snap.linked && !snap.removed, me: snap.linked ? snap.linked.kickName || '' : '' }
}

// The engine connects to the relays only while the feature is on (its load() starts it too).
const startEngine = engine.start.bind(engine)
engine.start = () => {
  if (on) startEngine()
}

function badge() {
  if (!on) {
    chrome.action.setBadgeText({ text: '' })
    return
  }
  if (!engine.state) return
  const info = tabInfo()
  // Waiting message requests count too (else nobody would notice them).
  chrome.action.setBadgeText({ text: info.n ? String(Math.min(info.n, 99)) : '' })
  chrome.action.setBadgeBackgroundColor({ color: '#53FC18' })
  chrome.action.setBadgeTextColor?.({ color: '#0B0C0E' })
  for (const p of tabPorts.values()) {
    try {
      p.postMessage({ type: 'badge', ...info })
    } catch {}
  }
}

// Kick pictures (lowercased Kick name → https url), kept for the browser session.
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

/** Someone new wrote: told once per request (their first held message, or once their bio proved
 *  them), nothing of what it says. */
async function notifyRequest(peer, proven) {
  const r = engine.requests().find((x) => x.contact.identity === peer)
  if (!r || (r.messages.length !== 1 && !proven)) return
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

// ---- kick.com lookups: done here, where page scripts can't answer in kick.com's place

const KICK = 'https://kick.com'
const slugOf = (name) => encodeURIComponent(String(name).toLowerCase().replace(/_/g, '-'))

/** kick.com's JSON for `path` → its body, 'missing' (404) or null (not reached). */
async function kickJson(path) {
  try {
    const r = await fetch(KICK + path, { credentials: 'include', cache: 'no-store', headers: { Accept: 'application/json' } })
    if (r.status === 404) return 'missing'
    if (!r.ok) return null
    return await r.json()
  } catch {
    return null
  }
}

/** A Kick user's public profile → { id, name, bio, avatar }, 'missing', or null (kick.com not reached). */
async function kickProfile(name) {
  // Channel addresses write a name's underscores as dashes.
  name = String(name || '').trim().replace(/^@/, '').replace(/-/g, '_')
  if (!kickNameOk(name)) return 'missing'
  const d = await kickJson('/api/v2/channels/' + slugOf(name))
  if (d === 'missing' || d == null) return d
  const id = d.user_id ?? d.user?.id
  const uname = d.user?.username || name
  if (!kickIdOk(id) || !kickNameOk(uname)) return 'missing'
  const avatar = typeof d.user?.profile_pic === 'string' && AVATAR_OK.test(d.user.profile_pic) ? d.user.profile_pic : null
  if (avatar) rememberAvatar(uname, avatar)
  return { id, name: uname, bio: typeof d.user?.bio === 'string' ? d.user.bio : '', avatar }
}

/** The Kick account signed in on kick.com ({ id, name }), or null when kick.com won't say. */
async function kickMe() {
  const d = await kickJson('/api/v1/user')
  return d && d !== 'missing' && kickIdOk(d.id) && kickNameOk(d.username) ? { id: d.id, name: d.username } : null
}

/** kick.com's own fetch in a tab (through its script and the page world): for pictures and emotes
 *  only, as page scripts could answer it themselves. */
let pageSeq = 0
const pageWaits = new Map()
function pageFetch(tab, url) {
  const p = tabPorts.get(tab)
  if (!p) return Promise.resolve(null)
  const id = ++pageSeq
  return new Promise((resolve) => {
    pageWaits.set(id, { resolve, tab })
    try {
      p.postMessage({ type: 'pageFetch', id, url })
    } catch {
      pageWaits.delete(id)
      return resolve(null)
    }
    setTimeout(() => pageWaits.delete(id) && resolve(null), 9000)
  })
}

/** A Kick picture to show (Kick's default one when none is known). */
const pictures = new Map()
async function pictureOf(name, tab) {
  name = name.replace(/-/g, '_')
  if (!kickNameOk(name)) return null
  const key = name.toLowerCase()
  const hit = pictures.get(key)
  if (hit && Date.now() - hit.at < 600_000) return hit.url
  const p = await kickProfile(name)
  let url = p && p !== 'missing' ? p.avatar : null
  if (p == null && tab != null) {
    const d = await pageFetch(tab, '/api/v2/channels/' + slugOf(name))
    const pic = d && d.user && d.user.profile_pic
    if (typeof pic === 'string' && AVATAR_OK.test(pic)) {
      url = pic
      rememberAvatar(name, pic)
    }
  }
  url ||= defaultAvatar(key)
  pictures.set(key, { at: Date.now(), url })
  while (pictures.size > 300) pictures.delete(pictures.keys().next().value)
  return url
}

/** Kick's default emotes (its Global set and its emoji), from the user's own channel's list. */
let emoteSets = null
async function kickEmotes(tab) {
  if (emoteSets) return emoteSets
  const me = engine.state?.linked?.kickName
  const path = '/emotes/' + encodeURIComponent(kickNameOk(me) ? me.toLowerCase() : 'kick')
  let d = await kickJson(path)
  if (!Array.isArray(d) && tab != null) d = await pageFetch(tab, path)
  if (!Array.isArray(d)) return null
  const pick = (c) =>
    (Array.isArray(c && c.emotes) ? c.emotes : [])
      .filter((e) => e && /^\d{1,18}$/.test(String(e.id)) && /^[A-Za-z0-9_]{1,64}$/.test(e.name || '') && !e.subscribers_only)
      .map((e) => ({ id: String(e.id), name: e.name }))
      .slice(0, 400)
  emoteSets = [
    { key: 'kickGlobal', emotes: d.filter((c) => c && c.name === 'Global').flatMap(pick) },
    { key: 'kickEmojis', emotes: d.filter((c) => c && c.name === 'Emojis').flatMap(pick) },
  ].filter((s) => s.emotes.length)
  return emoteSets
}

/** Someone's Kick bio (read here) may carry their code, and has to keep it: once in ten minutes each
 *  (`force`, the user's "Check again": a few seconds). `again`: read even when proven already. */
const bioReadAt = new Map()
async function checkBioOf(peer, again = false, force = false) {
  const c = engine.contact(peer)
  if (!c || (c.kickVerified && !again) || !kickNameOk(c.kickName)) return { ok: !!(c && c.kickVerified), contact: c }
  const t = Date.now()
  if (t - (bioReadAt.get(peer) || 0) < (force ? 5000 : 600_000)) return { ok: !!c.kickVerified, contact: c }
  bioReadAt.set(peer, t)
  const u = await kickProfile(c.kickName)
  if (u == null) bioReadAt.delete(peer)
  // Only a bio read from their own account counts (kick.com not reached: nothing changes).
  if (u && u !== 'missing' && u.id === c.kickId) engine.checkBio(peer, u.bio)
  const now = engine.contact(peer)
  return { ok: !!(now && now.kickVerified), contact: now }
}

/** The user's own Kick bio, read here: without their code in it nothing is sent or let in (and nobody
 *  finds them). Read at start, every six hours and when the panel opens, once in ten minutes at most
 *  (`force`, the user's "Check again": a few seconds). Only a bio actually read changes anything. */
const OWN_BIO_EVERY = 6 * 3600_000
/** When it was last read (kept for the browser session: the worker comes and goes). */
let ownBioAt = null
let ownBioTried = 0
let ownBioBusy = null
async function readOwnBio(force = false, every = 600_000) {
  const l = engine.state?.linked
  const code = engine.myKickCode()
  const answer = (extra) => ({ code, proven: engine.ownProven(), ...extra })
  if (!code || !l || !kickNameOk(l.kickName)) return answer()
  if (ownBioAt == null) ownBioAt = (await chrome.storage.session.get('ownBioAt').catch(() => ({}))).ownBioAt || 0
  if (ownBioBusy) return ownBioBusy
  const t = Date.now()
  if (t - ownBioAt < (force ? 5000 : every) || t - ownBioTried < (force ? 5000 : 60_000)) return answer(ownBioAt ? { present: engine.ownProven() } : {})
  ownBioTried = t
  ownBioBusy = (async () => {
    const u = await kickProfile(l.kickName)
    // Not reached, or another account by that name now: nothing changes.
    if (!u || u === 'missing' || u.id !== l.kickId) return answer()
    ownBioAt = Date.now()
    chrome.storage.session.set({ ownBioAt }).catch(() => {})
    const present = engine.checkOwnBio(u.bio)
    if (present) checkHeldBios()
    return answer({ present })
  })().finally(() => (ownBioBusy = null))
  return ownBioBusy
}

/** Those held (strangers, or contacts whose proof went stale): their bios are read too. */
async function checkHeldBios() {
  await engine.refilled
  for (const peer of Object.keys(engine.state.requests).slice(0, 10)) checkBioOf(peer, true)
}

// ---- notifications and the toolbar button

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

// Wakes the worker now and then: the relays are connected again and what came meanwhile is fetched.
chrome.alarms.create('kcm-tick', { periodInMinutes: 1 })
chrome.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name !== 'kcm-tick') return
  engine.ready.then(() => {
    if (!on) return
    engine.start()
    engine.tick()
    readOwnBio(false, OWN_BIO_EVERY)
  })
})

// ---- ports

const TOKEN = /^[0-9a-f]{32}$/
const portToken = new WeakMap()

chrome.runtime.onConnect.addListener((port) => {
  const s = port.sender || {}
  // The panels: this extension's own pages. The kick.com script: the top frame of a kick.com tab.
  if (port.name === 'kcm-ui' && s.id === chrome.runtime.id && String(s.url || '').startsWith('chrome-extension://')) return uiPort(port)
  if (port.name === 'kcm-tab' && s.id === chrome.runtime.id && s.tab && s.frameId === 0 && /^https:\/\/kick\.com\//.test(s.url || '')) return tabPort(port)
  port.disconnect()
})

function bindFrame(token, port) {
  const f = frames.get(token)
  f.port = port
  portToken.set(port, token)
  try {
    port.postMessage({ type: 'init', init: f.init })
    for (const msg of f.queue.splice(0)) port.postMessage({ type: 'cmd', msg })
  } catch {}
}

function uiPort(port) {
  uiPorts.add(port)
  const opened = new Set()
  const tab = port.sender.tab ? port.sender.tab.id : null
  port.onDisconnect.addListener(() => {
    uiPorts.delete(port)
    for (const peer of opened) open.set(peer, Math.max(0, (open.get(peer) || 1) - 1))
    const token = portToken.get(port)
    if (token && frames.get(token)?.port === port) frames.get(token).port = null
    for (const [t, p] of early) if (p === port) early.delete(t)
  })
  port.onMessage.addListener(async (req) => {
    if (!req || typeof req !== 'object') return
    if (req.type === 'hello') {
      if (!TOKEN.test(req.token || '')) return
      const f = frames.get(req.token)
      if (f && f.tab === tab) bindFrame(req.token, port)
      else if (!f) early.set(req.token, port)
      return
    }
    if (req.type === 'toTab') {
      const token = portToken.get(port)
      const tp = token != null && tab != null ? tabPorts.get(tab) : null
      if (tp && frames.get(token)?.tab === tab) {
        try {
          tp.postMessage({ type: 'fromUi', token, msg: req.msg })
        } catch {}
      }
      return
    }
    await engine.ready
    let reply
    try {
      reply = await handle(req, opened, tab)
    } catch (e) {
      reply = { error: String(e && e.message ? e.message : e) }
    }
    try {
      port.postMessage({ type: 'reply', id: req.id, reply })
    } catch {}
  })
}

function tabPort(port) {
  const tab = port.sender.tab.id
  const old = tabPorts.get(tab)
  tabPorts.set(tab, port)
  if (old && old !== port) {
    shown.delete(old)
    try {
      old.disconnect()
    } catch {}
  }
  port.onDisconnect.addListener(() => {
    if (tabPorts.get(tab) !== port) return
    tabPorts.delete(tab)
    for (const [token, f] of frames) if (f.tab === tab) frames.delete(token)
    if (shown.delete(port)) engine.ready.then(presenceFromPanels)
  })
  port.onMessage.addListener(async (req) => {
    if (!req || typeof req !== 'object') return
    if (req.type === 'frame') {
      if (!TOKEN.test(req.token || '')) return
      const f = frames.get(req.token)
      if (f && f.tab !== tab) return
      if (f) f.init = req.init
      else frames.set(req.token, { tab, init: req.init, port: null, queue: [] })
      const e = early.get(req.token)
      if (e && e.sender.tab && e.sender.tab.id === tab) {
        early.delete(req.token)
        bindFrame(req.token, e)
      }
      return
    }
    if (req.type === 'unframe') {
      const f = frames.get(req.token)
      if (f && f.tab === tab) frames.delete(req.token)
      return
    }
    if (req.type === 'toUi') {
      const f = frames.get(req.token)
      if (!f || f.tab !== tab) return
      if (f.port) {
        try {
          f.port.postMessage({ type: 'cmd', msg: req.msg })
        } catch {}
      } else if (f.queue.length < 20) f.queue.push(req.msg)
      return
    }
    if (req.type === 'pageFetchReply') {
      const w = pageWaits.get(req.id)
      if (w && w.tab === tab) {
        pageWaits.delete(req.id)
        w.resolve(req.body ?? null)
      }
      return
    }
    await engine.ready
    let reply
    try {
      reply = await handleTab(req, port, tab)
    } catch (e) {
      reply = { error: String(e && e.message ? e.message : e) }
    }
    try {
      port.postMessage({ type: 'reply', id: req.id, reply })
    } catch {}
  })
  engine.ready.then(badge)
}

/** The kick.com script's few requests: nothing of what the chats say. */
async function handleTab(req, port, tab) {
  switch (req.type) {
    case 'state':
      return tabInfo()
    case 'peerByName': {
      // A profile's "Encrypted message": the chat with them when there is one.
      const snap = engine.snapshot()
      const name = String(req.name || '').toLowerCase()
      const c = snap.conversations.find((x) => (x.kickName || '').toLowerCase() === name)
      return { linked: !!snap.linked && !snap.removed, peer: c ? c.identity : null }
    }
    case 'hasChat':
      return { ok: engine.snapshot().conversations.some((c) => c.identity === req.peer) }
    case 'shown':
      // A panel or window (with the chat `peer`, or none) is on screen in this tab, or none is.
      if (req.on) shown.set(port, typeof req.peer === 'string' ? req.peer : '')
      else shown.delete(port)
      presenceFromPanels()
      return {}
    case 'wins': {
      // The chat windows open in this tab (kept for the session, so a reload brings them back).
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

/** The panels' requests (extension pages only). */
async function handle(req, opened, tab) {
  switch (req.type) {
    case 'state':
      return engine.snapshot()
    case 'linkOffer':
      return { offer: engine.linkOffer() }
    case 'unlink':
      await engine.unlink()
      return {}
    case 'findName': {
      // Looked up by the user: kick.com's word on who the name is (fetched here), then theirs.
      const u = await kickProfile(String(req.name || ''))
      if (u === 'missing') return { noUser: true }
      if (!u) return { unreachable: true }
      const r = await engine.findKickUser(u.id, u.bio)
      // Claimed, but no claimant's code in the bio: nobody to write to.
      if (r && r.unproven) return { unproven: true, name: u.name }
      return { contact: r, name: u.name }
    }
    case 'bio':
      return checkBioOf(req.peer, true, !!req.force)
    case 'myCode':
      return { code: engine.myKickCode() }
    case 'myBio':
      return readOwnBio(!!req.force)
    case 'presence':
      return engine.presenceOf(req.peer)
    case 'createKey': {
      let kick = await kickMe()
      if (!kick && req.name) {
        // Not readable: the name typed, its id from kick.com (the bio code proves it later).
        const u = await kickProfile(String(req.name))
        if (u === 'missing') return { error: 'no user' }
        if (!u) return { error: 'unreachable' }
        kick = { id: u.id, name: u.name }
      }
      if (!kick) return { needName: true }
      engine.createIdentity(kick)
      return {}
    }
    case 'exportKey':
      return { text: engine.exportIdentity(req.password) }
    case 'importKey':
      return { identity: await engine.importIdentity(req.text, req.password, await kickMe()) }
    case 'settings':
      return req.set ? engine.setSettings(req.set) : engine.settings()
    case 'relays': {
      // The relay list: another one (checked in the engine), back to the defaults, or how it is.
      if (Array.isArray(req.set)) engine.setRelays(req.set)
      else if (req.reset) engine.resetRelays()
      return { own: [...engine.state.relays], status: engine.relayStatus(), defaults: DEFAULT_RELAYS }
    }
    case 'contact':
      return { contact: engine.contact(req.peer) }
    case 'open':
      if (req.peer && !opened.has(req.peer)) {
        opened.add(req.peer)
        open.set(req.peer, (open.get(req.peer) || 0) + 1)
      }
      // Opened without the user (restored, or a link): read only once they act in it.
      if (req.read !== false) engine.markRead(req.peer)
      return { messages: engine.messages(req.peer), contact: engine.contact(req.peer) }
    case 'messages':
      return { messages: engine.messages(req.peer), contact: engine.contact(req.peer) }
    case 'close':
      if (opened.delete(req.peer)) open.set(req.peer, Math.max(0, (open.get(req.peer) || 1) - 1))
      return {}
    case 'read':
      engine.markRead(req.peer)
      return {}
    case 'send': {
      if (typeof req.text !== 'string' || !req.text || textChars(req.text) > MAX_TEXT_CHARS) return { error: 'bad text' }
      // Both Kick accounts proven by their bios, or nothing goes (told back to the window).
      const block = engine.sendBlock(req.peer)
      if (block) return { error: block }
      engine.send(req.peer, req.text, req.replyTo || null).catch(() => {})
      return {}
    }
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
      await engine.acceptRequest(req.peer)
      return { contact: engine.contact(req.peer) }
    case 'deleteRequest':
      engine.deleteRequest(req.peer)
      return {}
    case 'safety':
      return { code: engine.safetyCode(req.peer) }
    case 'verify':
      engine.setVerified(req.peer, !!req.on)
      return { contact: engine.contact(req.peer) }
    case 'picture':
      return { url: await pictureOf(String(req.name || ''), tab) }
    case 'emotes':
      return { sets: await kickEmotes(tab) }
    case 'newKey':
      return { key: Engine.newKey() }
    case 'contactKey':
      engine.setContactKey(req.peer, req.key ?? null)
      return { contact: engine.contact(req.peer) }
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

// ---- the feature

/** The background hook: the engine runs (and notifies) while the feature is on. */
export default function messengerWorker(ctx) {
  on = true
  prefs = ctx.settings()
  ctx.onSettings((v) => (prefs = v))
  engine.ready.then(() => {
    if (!on) return
    engine.start()
    badge()
    readOwnBio()
  })
  return () => {
    // Away first (watchers hear it while the relays are still there), then closed.
    if (engine.state) engine.setPresent(false)
    on = false
    engine.stop()
    badge()
  }
}

/** The messenger's privacy choices, kept in the engine's sealed state (synced to the other devices). */
export const bridge = {
  async get() {
    await engine.ready
    const snap = engine.snapshot()
    const s = engine.settings()
    return { available: !!snap.linked && !snap.removed, values: { presence: s.presence, readReceipts: s.readReceipts, policy: s.policy } }
  },
  /** `value` is already checked against the definition's control. */
  async set(key, value) {
    const now = await bridge.get()
    if (!now.available) return now
    if (!Object.hasOwn(now.values, key)) throw new Error('unknown setting')
    engine.setSettings({ [key]: value })
    return bridge.get()
  },
}

/** For the popup: the count on the messenger's entry. */
export async function status() {
  await engine.ready
  const i = tabInfo()
  return { unread: i.n, requests: i.reqs, linked: i.linked }
}

export const commands = {
  /** The conversation list on kick.com (a kick.com tab, or a new one). */
  open: () => showOnKick({ type: 'openList' }, 'kciktv-open'),
}
