// The extension's messenger: a device the phone lists in its signed directory (no identity key here).
// State is sealed with a non-extractable AES-GCM key kept in the same profile's IndexedDB: no shield against whoever has the whole profile.

import { generateSecretKey, getPublicKey } from 'nostr-tools'
import { bytesToHex, hexToBytes } from '@noble/hashes/utils.js'
import * as proto from './proto.js'
import { BACKUP_RELAYS, MAX_PEER_RELAYS, Pool, publishOnce } from './relay.js'
import { asciiLower, cleanOwnRelays, MAX_RELAYS, sameRelay, trimSlash } from './relayurl.js'

export { MAX_RELAYS }
export const DEFAULT_RELAYS = ['wss://relay.damus.io', 'wss://nos.lol', 'wss://relay.primal.net', 'wss://nostr.oxtr.dev']
/** The first defaults: a list that still has them all gets the ones added since (a backup relay). */
const FIRST_RELAYS = ['wss://relay.damus.io', 'wss://nos.lol', 'wss://relay.primal.net']
const HISTORY_CAP = 2000
const SEEN_CAP = 4000
/** Message ids deleted here, remembered so a relay can't bring them back. */
const DELETED_CAP = 5000
const CONTROL_AT_CAP = 2000
/** People who wrote without being contacts: kept in memory only, at most this many. */
const STRANGERS_CAP = 64
/** How far ahead of this clock a message's time may show. */
const AT_SKEW = 300
/** Wrong message keys from everyone together in an hour: past this, strangers' keys aren't even tried
 *  (new identities each get three tries, so only a global limit stops guessing 4 digits). */
const KEY_FAILURES_PER_HOUR = 20
/** "Wrong key" answers sent in an hour at most. */
const KEY_REPLIES_PER_HOUR = 10
/** Relay lookups for strangers' directories in an hour at most. */
const STRANGER_LOOKUPS_PER_HOUR = 60
/** Text held for one request at most (characters): what a stranger can make this browser store. */
const HELD_CHARS = 16000
/** How long a Kick bio proof lets messages straight in (ms). The code has to stay in the bio: past
 *  this, what comes is held until the bio is read again. */
export const PROOF_FRESH = 24 * 3600_000

const nowS = () => Math.floor(Date.now() / 1000)
/** Their Kick bio carried their code within PROOF_FRESH. */
const proofFresh = (c, t = Date.now()) => !!c.kickVerified && t - (c.kickVerifiedAt || 0) < PROOF_FRESH
/** Times (ms) in the last hour left in `list`: how many. */
function recent(list, t = Date.now()) {
  while (list.length && t - list[0] > 3600_000) list.shift()
  return list.length
}

const DB = 'kciktv-messenger'
function idb() {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB, 1)
    req.onupgradeneeded = () => req.result.createObjectStore('keys')
    req.onsuccess = () => resolve(req.result)
    req.onerror = () => reject(req.error)
  })
}
async function idbGet(key) {
  const db = await idb()
  return new Promise((resolve, reject) => {
    const r = db.transaction('keys').objectStore('keys').get(key)
    r.onsuccess = () => resolve(r.result)
    r.onerror = () => reject(r.error)
  })
}
async function idbPut(key, value) {
  const db = await idb()
  return new Promise((resolve, reject) => {
    const t = db.transaction('keys', 'readwrite')
    t.objectStore('keys').put(value, key)
    t.oncomplete = () => resolve()
    t.onerror = () => reject(t.error)
  })
}
async function storeKey() {
  let key = await idbGet('store')
  if (!key) {
    key = await crypto.subtle.generateKey({ name: 'AES-GCM', length: 256 }, false, ['encrypt', 'decrypt'])
    await idbPut('store', key)
  }
  return key
}
const AAD = new TextEncoder().encode('kciktv-ext-store-v1')
async function seal(state) {
  const key = await storeKey()
  const iv = crypto.getRandomValues(new Uint8Array(12))
  const ct = await crypto.subtle.encrypt({ name: 'AES-GCM', iv, additionalData: AAD }, key, new TextEncoder().encode(JSON.stringify(state)))
  return bytesToHex(iv) + ':' + bytesToHex(new Uint8Array(ct))
}
async function unseal(blob) {
  const [iv, ct] = blob.split(':')
  const key = await storeKey()
  const pt = await crypto.subtle.decrypt({ name: 'AES-GCM', iv: hexToBytes(iv), additionalData: AAD }, key, hexToBytes(ct))
  return JSON.parse(new TextDecoder().decode(pt))
}

function fresh() {
  return {
    v: 1,
    deviceSk: null,
    deviceName: browserName(),
    pendingLink: null,
    linked: null, // { identity, kickId, kickName, by, at }
    myDevices: [],
    myDirectoryAt: 0,
    contacts: {}, // identity → { kickId, kickName, devices, directoryAt, verified, keyChanged }
    pins: {}, // kick id → identity
    conversations: {}, // identity → [{ id, mine, text, at, status, replyTo }]
    unread: {},
    seen: [],
    inboxSince: 0,
    relays: DEFAULT_RELAYS,
    hidePresence: false,
    hideReadReceipts: false,
    // This browser holds the identity key itself (made or imported here), not only linked to it.
    identitySk: null,
    myDeviceList: [], // [{ pk, name, added, kem }]: the own directory, as this browser publishes it
    directoryPublished: 0,
    kemKeys: [], // this device's ML-KEM keys [{ seed, created }], newest last
    myKems: {}, // my devices' ML-KEM keys (device → base64), from the own directory
    kemSentAt: 0,
    // Messages from people not proven yet (identity → messages), held until let in.
    requests: {},
    // When this user's own Kick bio last carried their code (ms; 0: not proven). Unproven, nothing
    // is sent or let in: the account could be anyone's.
    ownProvenAt: 0,
    allowUnverified: false,
    // Strangers: as requests ('contacts') or not at all ('nobody'). Never straight in.
    writePolicy: 'contacts',
    // My message key (4 digits): strangers without it are dropped. null: not asked.
    writeKey: null,
    // When those (or the blocked list) last changed, here or on my other device.
    privacyAt: 0,
    // Who I blocked (identities), as my devices agree.
    blocked: [],
    // Per chat, this browser only: { mutedUntil, pinnedAt, noSound, markedUnread }.
    chatPrefs: {},
    // Message ids deleted here (oldest first).
    deleted: [],
    // The newest control of each kind from each device ("device:kind" → rumor time).
    controlAt: {},
    // When strangers' message keys were wrong lately (ms, all identities together).
    keyFailures: [],
  }
}

const blank = () => ({ kickId: 0, kickName: '', devices: [], directoryAt: 0, verified: false, keyChanged: false })

/** New requests taken in an hour at most (a flood of strangers is dropped past this). */
const NEW_REQUESTS_PER_HOUR = 20
/** Wrong message keys from one sender before they are ignored. */
const KEY_STRIKES = 3

/** A contact as the panels see it: their key itself stays here (only that one is set). */
function view(identity, c) {
  const { theirKey, keyStrikes, push, ...rest } = c
  return { identity, ...rest, hasKey: !!theirKey }
}

/** Requests kept at most (people), and messages in one (the app keeps the same). */
const MAX_REQUESTS = 50
const REQUEST_MESSAGES = 20

/** How far a message of mine got: it only goes forward. */
const RANK = { pending: 0, failed: 0, sent: 1, delivered: 2, read: 3 }

function browserName() {
  const ua = (globalThis.navigator && navigator.userAgent) || ''
  const os = /Windows/.test(ua) ? 'Windows' : /Mac OS/.test(ua) ? 'macOS' : /Linux/.test(ua) ? 'Linux' : /CrOS/.test(ua) ? 'ChromeOS' : ''
  const br = /Edg\//.test(ua) ? 'Edge' : /OPR\//.test(ua) ? 'Opera' : /Brave/.test(ua) ? 'Brave' : 'Chrome'
  return os ? `${br} (${os})` : br
}

export class Engine {
  constructor(onChange) {
    this.onChange = onChange || (() => {})
    this.state = null
    this.pool = null
    this.saveTimer = null
    this.relayUp = 0
    this.relayTotal = 0
    // Presence: pulled only for the chat on screen.
    this.present = false
    this.leftAt = 0
    this.watching = null
    this.askedAt = 0
    this.watchers = new Map()
    this.replied = new Map()
    this.presence = new Map()
    this.ephSeen = []
    // Strangers' contacts (identity → contact), least recently used first: never saved.
    this.strangers = new Map()
    this.keyReplies = []
    this.lookups = []
    // Why the last save failed (null: it didn't).
    this.saveError = null
    // The own directory as last signed here (sent again to each relay that connects).
    this.myDirectory = null
    // One connection to a relay outside the pool (a stand-in in the tests).
    this.publishOnce = publishOnce
    this.ready = this.load()
  }

  async load() {
    const { kcm } = await chrome.storage.local.get('kcm')
    if (kcm) {
      try {
        this.state = { ...fresh(), ...(await unseal(kcm)) }
      } catch {
        // The key in IndexedDB is gone (site data cleared): start over.
        this.state = fresh()
      }
    } else {
      this.state = fresh()
    }
    const rl = this.state.relays || []
    if (FIRST_RELAYS.every((r) => rl.includes(r))) this.state.relays = [...rl, ...DEFAULT_RELAYS.filter((r) => !rl.includes(r))]
    // A time far ahead (saved before this was checked) would hide everything until then.
    this.state.inboxSince = Math.min(this.state.inboxSince || 0, nowS() + proto.MAX_SKEW)
    if (!this.state.deviceSk) {
      this.state.deviceSk = bytesToHex(generateSecretKey())
      this.save()
    }
    this.rotateKem()
    this.start()
  }

  save(now = false) {
    clearTimeout(this.saveTimer)
    const write = async () => {
      try {
        await chrome.storage.local.set({ kcm: await seal(this.state) })
        if (this.saveError) {
          this.saveError = null
          this.changed('saveError')
        }
      } catch (e) {
        // Over the storage quota (or IndexedDB gone): shown, not swallowed.
        const why = String((e && e.message) || e)
        if (this.saveError !== why) {
          this.saveError = why
          this.changed('saveError')
        }
      }
    }
    if (now) return write()
    this.saveTimer = setTimeout(write, 800)
  }

  get sk() {
    return hexToBytes(this.state.deviceSk)
  }
  get devicePk() {
    return getPublicKey(this.sk)
  }

  changed(what) {
    this.onChange(what)
  }

  start() {
    if (this.pool) return
    this.pool = new Pool(this.state.relays, {
      onEvent: (sub, ev) => this.onEvent(sub, ev),
      onStatus: (up, total) => {
        this.relayUp = up
        this.relayTotal = total
        this.changed('relays')
      },
      onOpen: (url) => this.onRelayOpen(url),
      backups: BACKUP_RELAYS,
    })
    this.pool.subscribe('inbox', [proto.inboxFilter(this.devicePk, this.state.inboxSince)])
    this.pool.subscribe('presence', [{ kinds: [proto.KIND_EPHEMERAL_WRAP], '#p': [this.devicePk], since: Math.floor(Date.now() / 1000) }])
    this.subscribeDirectories()
    // The key holder: the own directory first (another device may have changed it), then published.
    if (this.state.identitySk) this.refreshMine().then(() => this.publishDirectory(false))
    // Done once the held requests' senders are known again (their bios can be read then).
    this.refilled = this.refillStrangers().catch(() => {})
  }

  /** A relay connected: what it may have missed of our directory. */
  onRelayOpen(url) {
    const st = this.state
    const d = this.myDirectory
    if (d && st.identitySk && st.linked && d.pubkey === st.linked.identity) this.pool?.sendEvent?.(url, d)
  }

  /** The relays in use and whether each is connected: the user's, then the backups while they are on. */
  relayStatus() {
    if (this.pool && typeof this.pool.relayStatus === 'function') return this.pool.relayStatus()
    return this.state.relays.map((url) => ({ url, up: false, backup: false }))
  }

  /** Other relays: wss:// (or ws:// for a relay of one's own), at most MAX_RELAYS. The pool starts
   *  again on them and the directory names them. False (nothing changed) for an empty or unchanged list. */
  setRelays(list) {
    const clean = cleanOwnRelays(list)
    const st = this.state
    if (!clean.length) return false
    if (clean.length === st.relays.length && clean.every((u, i) => u === st.relays[i])) return false
    st.relays = clean
    // Signed again with the new list.
    st.directoryPublished = 0
    this.myDirectory = null
    this.save()
    if (this.pool) {
      this.stop()
      this.start()
    } else this.publishDirectory(false)
    this.changed('relays')
    return true
  }

  /** Back to DEFAULT_RELAYS. */
  resetRelays() {
    return this.setRelays(DEFAULT_RELAYS)
  }

  /** Wraps for a contact's devices also left on the relays their directory names that the pool does
   *  not have (one connection each, closed after). → the ids a relay there took. */
  alsoToPeer(peer, wraps) {
    const c = this.contactOf(peer)
    if (!this.pool || !c || !Array.isArray(c.relays) || !c.relays.length) return Promise.resolve(new Set())
    const mine = this.relayStatus().map((r) => asciiLower(trimSlash(r.url)))
    const extra = c.relays.filter((r) => proto.relayUrlOk(r, false) && !mine.includes(asciiLower(trimSlash(r)))).slice(0, MAX_PEER_RELAYS)
    const theirs = wraps.filter((w) => c.devices.includes(w.to)).map((w) => w.event)
    if (!extra.length || !theirs.length) return Promise.resolve(new Set())
    return Promise.all(extra.map((url) => this.publishOnce(url, theirs).catch(() => []))).then((lists) => new Set(lists.flat()))
  }

  /** Who the waiting requests are from (their profiles live in memory only). */
  async refillStrangers() {
    const ids = Object.keys(this.state.requests).filter((p) => !this.contactOf(p)).slice(0, 50)
    if (!ids.length || !this.pool) return
    const events = await this.pool.query([proto.directoryFilterByIdentity(ids)])
    const best = new Map()
    for (const e of events) {
      const p = proto.parseDirectory(e)
      if (p && ids.includes(p.identity) && !(best.get(p.identity)?.createdAt >= p.createdAt)) best.set(p.identity, p)
    }
    for (const p of best.values()) this.applyDirectory(p, false, false)
  }

  /** A contact, or a stranger held in memory. */
  contactOf(peer) {
    return this.state.contacts[peer] || this.strangers.get(peer) || null
  }

  rememberStranger(peer, c) {
    this.strangers.delete(peer)
    this.strangers.set(peer, c)
    while (this.strangers.size > STRANGERS_CAP) this.strangers.delete(this.strangers.keys().next().value)
  }

  /** A stranger the user let in (wrote to, accepted, verified) becomes a kept contact. → it, or null. */
  keep(peer) {
    const st = this.state
    if (st.contacts[peer]) return st.contacts[peer]
    const c = this.strangers.get(peer)
    if (!c) return null
    this.strangers.delete(peer)
    st.contacts[peer] = c
    this.save()
    this.subscribeDirectories()
    return c
  }

  /** Pinned for their Kick account by the user's own doing; never over another pin. */
  pinIfFree(peer) {
    const c = this.contactOf(peer)
    if (c && c.kickId > 0 && !this.state.pins[c.kickId]) this.state.pins[c.kickId] = peer
  }

  isDeleted(id) {
    return (this.state.deleted || []).includes(id)
  }

  tombstone(ids) {
    const d = (this.state.deleted ||= [])
    for (const id of ids) if (!d.includes(id)) d.push(id)
    if (d.length > DELETED_CAP) d.splice(0, d.length - DELETED_CAP)
  }

  /** Whether a control of `kind` from `device` sent at `at` is not older than the newest taken. */
  freshControl(device, kind, at) {
    const st = this.state
    const map = (st.controlAt ||= {})
    const key = `${device}:${kind}`
    // Capped: one dated far ahead can't shut out the later ones.
    const t = Math.min(Number(at) || 0, nowS() + proto.MAX_SKEW)
    if (map[key] != null && t < map[key]) return false
    if (map[key] == null) {
      const keys = Object.keys(map)
      if (keys.length >= CONTROL_AT_CAP) delete map[keys.reduce((a, b) => (map[a] <= map[b] ? a : b))]
    }
    map[key] = t
    return true
  }

  stop() {
    this.pool?.close()
    this.pool = null
  }

  subscribeDirectories() {
    const ids = Object.keys(this.state.contacts)
    if (this.state.linked) ids.push(this.state.linked.identity)
    if (ids.length) this.pool?.subscribe('dirs', [proto.directoryFilterByIdentity(ids)])
  }

  onEvent(sub, ev) {
    if (ev.kind === proto.KIND_WRAP) this.onWrap(ev)
    else if (ev.kind === proto.KIND_EPHEMERAL_WRAP) this.onPresence(ev)
    else if (ev.kind === proto.KIND_DIRECTORY) {
      const p = proto.parseDirectory(ev)
      if (p && (this.state.contacts[p.identity] || p.identity === this.state.linked?.identity)) this.applyDirectory(p, false, false)
    }
  }

  markSeen(id) {
    const s = this.state.seen
    if (s.includes(id)) return false
    s.push(id)
    if (s.length > SEEN_CAP) s.splice(0, s.length - SEEN_CAP)
    return true
  }

  async onWrap(wrap) {
    // Checked before it counts as seen: a forged copy with the real id can't shut the real one out.
    if (!wrap || !proto.verifyEvent(wrap)) return
    if (!this.markSeen(wrap.id)) return
    this.save()
    let opened
    try {
      opened = proto.openWrap(this.sk, wrap, this.state.kemKeys)
    } catch {
      return
    }
    // Only a wrap that opened moves the inbox on, and never far past this clock.
    const since = Math.min(wrap.created_at, nowS() + proto.MAX_SKEW)
    if (since > this.state.inboxSince) this.state.inboxSince = since
    const { rumor } = opened
    if (rumor.kind === proto.KIND_LINK) return this.onLinkGrant(rumor)
    const st = this.state
    if (!st.linked) return
    if (rumor.kind === proto.KIND_CONTROL) {
      const at = rumor.created_at
      const k = proto.readDeviceKem(rumor)
      if (k) return this.freshControl(k.senderDevice, 'device_kem', at) && this.onDeviceKem(k)
      const push = proto.readPush(rumor)
      if (push) return this.freshControl(push.senderDevice, 'push', at) && this.onPush(push)
      const privacy = proto.readPrivacy(rumor)
      if (privacy) return this.freshControl(privacy.senderDevice, 'privacy', at) && this.onPrivacy(privacy)
      const rejected = proto.readKeyRejected(rumor)
      if (rejected) return this.onKeyRejected(rejected)
      return this.onReceipt(proto.readReceipt(rumor))
    }
    const m = proto.readMessage(rumor)
    if (!m) return
    // Their clock, but not ahead of ours (else it would sort under every later message).
    m.createdAt = Math.min(m.createdAt, nowS() + AT_SKEW)
    const me = st.linked.identity
    if (m.senderIdentity === me) {
      // My own message, from my phone (or another linked device).
      if (!st.myDevices.includes(m.senderDevice)) await this.refreshMine()
      if (!this.state.myDevices.includes(m.senderDevice)) return
      // Written to from my other device: kept (and pinned, when free) as I would here.
      if (!this.keep(m.to)) await this.lookupIdentity(m.to, true)
      if (!this.keep(m.to)) return
      this.pinIfFree(m.to)
      return this.deliver(m.to, m, true)
    }
    if (m.to !== me) return
    const peer = m.senderIdentity
    let c = this.contactOf(peer)
    if (!c || !c.devices.includes(m.senderDevice)) {
      if (!st.contacts[peer]) {
        // A stranger: no lookup for one who would be dropped anyway, and only so many an hour.
        if ((st.blocked || []).includes(peer) || st.writePolicy === 'nobody') return
        if (st.writeKey && recent(st.keyFailures || []) >= KEY_FAILURES_PER_HOUR) return
        if (recent(this.lookups) >= STRANGER_LOOKUPS_PER_HOUR) return
        this.lookups.push(Date.now())
      }
      await this.lookupIdentity(peer, false)
      c = this.contactOf(peer)
    }
    if (!c || !c.devices.includes(m.senderDevice)) return
    this.deliver(peer, m, false)
  }

  /** Someone I let in: accepted, written to or safety code checked (a Kick proof alone: still a stranger). */
  knows(peer) {
    const st = this.state
    const c = st.contacts[peer]
    if (!c) return false
    return !!(c.verified || c.accepted || (st.conversations[peer] || []).some((m) => m.mine))
  }

  /** Whether someone may write straight in: only proven accounts talk (mine and theirs carry the code
   *  in the Kick bio, theirs read within PROOF_FRESH), and only those I know (strangers: requests),
   *  never the blocked. */
  mayWrite(peer) {
    if ((this.state.blocked || []).includes(peer) || !this.ownProven()) return false
    const c = this.state.contacts[peer]
    if (!c || !proofFresh(c)) return false
    return this.knows(peer)
  }

  /** This user's own Kick bio carries their code. */
  ownProven() {
    return (this.state.ownProvenAt || 0) > 0
  }

  /** Room for one more new request this hour (counted when there is). */
  takeNewRequest() {
    const t = Date.now()
    this.newRequests = (this.newRequests || []).filter((x) => t - x < 3600_000)
    if (this.newRequests.length >= NEW_REQUESTS_PER_HOUR) return false
    this.newRequests.push(t)
    return true
  }

  /** Someone not proven yet: their message waits in the requests (no receipt, nothing heard). */
  hold(peer, m) {
    const st = this.state
    const reqs = st.requests
    // A contact unproven (or not read lately): held until their bio is read again.
    const known = this.knows(peer)
    // Nobody new may reach me; or too many new strangers this hour: dropped.
    if (!known && st.writePolicy === 'nobody') return
    if (!known && !reqs[peer] && !this.takeNewRequest()) return
    if (!reqs[peer] && Object.keys(reqs).length >= MAX_REQUESTS) {
      const oldest = Object.entries(reqs).sort((a, b) => (a[1].at(-1)?.at || 0) - (b[1].at(-1)?.at || 0))[0]
      if (oldest) delete reqs[oldest[0]]
    }
    const list = (reqs[peer] ||= [])
    if (list.some((x) => x.id === m.id)) return
    list.push({ id: m.id, mine: false, text: m.text, at: m.createdAt, status: 'received', replyTo: m.replyTo || null })
    list.sort((a, b) => a.at - b.at)
    if (list.length > REQUEST_MESSAGES) list.splice(0, list.length - REQUEST_MESSAGES)
    let held = list.reduce((a, x) => a + x.text.length, 0)
    while (list.length > 1 && held > HELD_CHARS) held -= list.shift().text.length
    this.save()
    this.changed({ type: 'request', peer })
  }

  /** Held messages come in once they may write. */
  release(peer) {
    const st = this.state
    const held = st.requests[peer]
    if (!held || !this.mayWrite(peer)) return
    delete st.requests[peer]
    for (const m of held) this.deliver(peer, { id: m.id, text: m.text, createdAt: m.at, replyTo: m.replyTo }, false)
    this.save()
    this.changed('contacts')
  }

  requests() {
    const st = this.state
    // A stranger's profile lives in memory only: until it is looked up again, the identity alone.
    return Object.entries(st.requests)
      // Held from the unproven (or a contact whose proof is being read again): not shown.
      .filter(([peer, list]) => list.length && !this.knows(peer) && !!this.contactOf(peer)?.kickVerified)
      .map(([peer, messages]) => ({ contact: view(peer, this.contactOf(peer) || blank()), messages }))
      .sort((a, b) => (b.messages.at(-1)?.at || 0) - (a.messages.at(-1)?.at || 0))
  }

  async acceptRequest(peer) {
    if (!this.contactOf(peer)) await this.lookupIdentity(peer, true)
    const c = this.keep(peer)
    if (!c) return
    c.accepted = true
    this.pinIfFree(peer)
    this.save()
    this.release(peer)
    this.changed('contacts')
  }

  deleteRequest(peer) {
    this.tombstone((this.state.requests[peer] || []).map((m) => m.id))
    delete this.state.requests[peer]
    this.save()
    this.changed('contacts')
  }

  deliver(peer, m, mine) {
    const st0 = this.state
    // Deleted here: a relay handing it over again doesn't bring it back.
    if (this.isDeleted(m.id)) return
    if (!mine) {
      // Blocked: dropped (nothing told back).
      if ((st0.blocked || []).includes(peer)) return
      // A stranger, when I ask for a key: theirs must match (three wrong ones: ignored for good).
      if (st0.writeKey && !this.knows(peer)) {
        const c = this.contactOf(peer)
        if (!c || (c.keyStrikes || 0) >= KEY_STRIKES) return
        const t = Date.now()
        const fails = (st0.keyFailures ||= [])
        if (recent(fails, t) >= KEY_FAILURES_PER_HOUR) return
        if (m.key !== st0.writeKey) {
          fails.push(t)
          c.keyStrikes = (c.keyStrikes || 0) + 1
          this.save()
          // Told once per wrong try (how many are left); after the last one, or past the hour's
          // answers: silence.
          if (st0.linked && this.pool && recent(this.keyReplies, t) < KEY_REPLIES_PER_HOUR) {
            this.keyReplies.push(t)
            const control = { t: 'key_rejected', id: m.id, left: KEY_STRIKES - c.keyStrikes }
            const wraps = proto.sealControl(this.sk, st0.linked.identity, peer, control, this.contactTargets(peer))
            for (const w of wraps) this.pool.publish(w.event).catch(() => {})
            this.alsoToPeer(peer, wraps)
          }
          return
        }
      }
    }
    if (!mine && !this.mayWrite(peer)) return this.hold(peer, m)
    if (mine && st0.contacts[peer]) st0.contacts[peer].accepted = true
    const list = (this.state.conversations[peer] ||= [])
    if (list.some((x) => x.id === m.id)) return
    const msg = { id: m.id, mine, text: m.text, at: m.createdAt, status: mine ? 'sent' : 'received', replyTo: m.replyTo || null }
    list.push(msg)
    list.sort((a, b) => a.at - b.at)
    if (list.length > HISTORY_CAP) list.splice(0, list.length - HISTORY_CAP)
    if (!mine) this.state.unread[peer] = (this.state.unread[peer] || 0) + 1
    this.save()
    this.changed({ type: 'message', peer, message: msg })
    if (!mine) this.queueDelivered(peer, msg.id)
    // Answered from my other device: what they wrote meanwhile comes in.
    else this.release(peer)
  }

  setStatus(peer, id, status) {
    const m = (this.state.conversations[peer] || []).find((x) => x.id === id && x.mine)
    if (!m) return
    const forward = RANK[status] > RANK[m.status] || (m.status === 'pending' && status === 'failed')
    if (!forward) return
    m.status = status
    this.save()
    this.changed({ type: 'status', peer, id, status })
  }

  /** "Delivered" for messages from them, sent together after a moment. */
  queueDelivered(peer, id) {
    this.pendingReceipts ||= new Map()
    if (!this.pendingReceipts.has(peer)) this.pendingReceipts.set(peer, [])
    this.pendingReceipts.get(peer).push(id)
    if (this.receiptTimer) return
    this.receiptTimer = setTimeout(() => {
      this.receiptTimer = null
      const all = [...this.pendingReceipts]
      this.pendingReceipts.clear()
      for (const [p, ids] of all) {
        const list = this.state.conversations[p] || []
        // Read meanwhile: those went as "read".
        const left = ids.filter((i) => list.some((m) => m.id === i && m.status === 'received')).slice(-60)
        if (left.length) this.sendReceipt(p, false, left, true)
      }
    }, 1500)
  }

  sendReceipt(peer, read, ids, toPeer) {
    const st = this.state
    if (!st.linked || !this.pool) return
    const r = [...(toPeer ? this.contactTargets(peer) : []), ...(read ? this.ownTargets() : [])]
    if (!r.length) return
    const wraps = proto.sealControl(this.sk, st.linked.identity, peer, { t: 'receipt', read, ids }, r)
    for (const w of wraps) this.pool.publish(w.event).catch(() => {})
    if (toPeer) this.alsoToPeer(peer, wraps)
  }

  onReceipt(r) {
    const st = this.state
    if (!r) return
    const me = st.linked.identity
    if (r.senderIdentity === me) {
      // Read on my other device.
      if (!r.read || !st.myDevices.includes(r.senderDevice)) return
      const list = st.conversations[r.to] || []
      let changed = false
      for (const m of list) {
        if (!m.mine && m.status === 'received' && r.ids.includes(m.id)) {
          m.status = 'read'
          changed = true
        }
      }
      if (!changed) return
      const left = list.filter((m) => !m.mine && m.status === 'received').length
      if (left) st.unread[r.to] = Math.min(st.unread[r.to] || 0, left)
      else delete st.unread[r.to]
      this.save()
      this.changed('read')
      return
    }
    if (r.to !== me) return
    const c = st.contacts[r.senderIdentity]
    if (!c || !c.devices.includes(r.senderDevice)) return
    // Read receipts off here: theirs show as "delivered".
    const status = r.read && !st.hideReadReceipts ? 'read' : 'delivered'
    for (const id of r.ids) this.setStatus(r.senderIdentity, id, status)
  }

  settings() {
    const st = this.state
    return { presence: !st.hidePresence, readReceipts: !st.hideReadReceipts, policy: st.writePolicy === 'nobody' ? 'nobody' : 'contacts', key: st.writeKey || null }
  }

  /** A new random 4-digit message key (not set yet). */
  static newKey() {
    const n = crypto.getRandomValues(new Uint32Array(1))[0] % 10000
    return String(n).padStart(4, '0')
  }

  /** Who may write, my key and my blocked list, to my other devices (the newest wins there). */
  tellPrivacy() {
    const st = this.state
    if (!st.linked || !this.pool) return
    const others = this.ownTargets()
    if (!others.length) return
    const control = { t: 'privacy', policy: st.writePolicy === 'nobody' ? 'nobody' : 'contacts', at: st.privacyAt || 0 }
    if (st.writeKey) control.key = st.writeKey
    if ((st.blocked || []).length) control.blocked = [...st.blocked].sort().slice(0, 500)
    for (const w of proto.sealControl(this.sk, st.linked.identity, st.linked.identity, control, others)) this.pool.publish(w.event).catch(() => {})
  }

  /** My other device changed who may write, the key or whom I blocked: taken when newer. */
  onPrivacy(p) {
    const st = this.state
    if (!p || p.senderIdentity !== st.linked.identity || !st.myDevices.includes(p.senderDevice)) return
    if (p.at <= (st.privacyAt || 0)) return
    st.privacyAt = p.at
    const keyChanged = !!st.writeKey !== !!p.key
    st.writeKey = p.key
    st.writePolicy = p.policy === 'nobody' ? 'nobody' : 'contacts'
    st.blocked = p.blocked
    for (const b of p.blocked) delete st.requests[b]
    if (st.writePolicy === 'nobody') this.dropStrangersHeld()
    this.save()
    if (keyChanged) this.publishDirectory(true)
    this.changed('contacts')
  }

  /** "Nobody new": strangers' held messages go; contacts' wait for their proof. */
  dropStrangersHeld() {
    const st = this.state
    for (const p of Object.keys(st.requests)) if (!this.knows(p)) delete st.requests[p]
  }

  /** They say my message to them had a wrong (or no) key: it failed, and how many tries are left. */
  onKeyRejected(k) {
    const st = this.state
    if (k.to !== st.linked.identity) return
    const c = st.contacts[k.senderIdentity]
    if (!c || !c.devices.includes(k.senderDevice)) return
    // Tries only go down (the answers may come in any order); a new key starts again.
    c.keyRejected = c.keyRejected == null ? k.left : Math.min(c.keyRejected, k.left)
    const m = (st.conversations[k.senderIdentity] || []).find((x) => x.id === k.id && x.mine)
    if (m && m.status !== 'read') m.status = 'failed'
    this.save()
    if (m) this.changed({ type: 'status', peer: k.senderIdentity, id: m.id, status: 'failed' })
    this.changed('contacts')
  }

  /** Their message key as the user typed it (null: forget it); it goes inside my messages to them. */
  setContactKey(peer, key) {
    const c = this.keep(peer)
    if (!c) return false
    const k = key == null ? '' : String(key).trim()
    c.theirKey = /^\d{4}$/.test(k) ? k : null
    // A new try (unless they stopped listening for good).
    if (c.keyRejected !== 0) c.keyRejected = null
    this.save()
    this.changed('contacts')
    return true
  }

  setSettings({ presence, readReceipts, policy, key }) {
    const st = this.state
    let privacy = false
    if (policy === 'contacts' || policy === 'nobody') {
      if (st.writePolicy !== policy) {
        st.writePolicy = policy
        if (policy === 'nobody') this.dropStrangersHeld()
        privacy = true
      }
    }
    if (key !== undefined) {
      const k = key === null ? null : /^\d{4}$/.test(String(key)) ? String(key) : st.writeKey
      if (k !== st.writeKey) {
        const flag = !!k !== !!st.writeKey
        st.writeKey = k
        privacy = true
        if (flag) this.publishDirectory(true)
      }
    }
    if (privacy) {
      st.privacyAt = Math.floor(Date.now() / 1000)
      this.tellPrivacy()
      this.changed('contacts')
    }
    if (presence !== undefined && presence === st.hidePresence) {
      if (!presence) {
        // Last word to those looking: not here (and no time).
        for (const peer of this.watchers.keys()) {
          const c = st.contacts[peer]
          if (c && st.linked && this.pool)
            for (const w of proto.sealPresence(this.sk, st.linked.identity, peer, { online: false, seen: 0, ask: false }, this.contactTargets(peer))) this.pool.publish(w.event).catch(() => {})
        }
        this.watchers.clear()
        this.presence.clear()
      }
      st.hidePresence = !presence
      if (presence && this.watching) this.sendPresence(this.watching, true)
    }
    if (readReceipts !== undefined) st.hideReadReceipts = !readReceipts
    this.save()
    return this.settings()
  }

  /** Starts (or shows again) the QR code the phone scans. */
  linkOffer() {
    const st = this.state
    if (!st.pendingLink || Date.now() - st.pendingLink.at > 30 * 60_000) {
      st.pendingLink = { secret: proto.newSecret(), at: Date.now(), parts: {} }
      this.save()
    }
    return proto.linkOffer(this.devicePk, st.pendingLink.secret, st.deviceName)
  }

  async onLinkGrant(rumor) {
    const st = this.state
    if (!st.pendingLink) return
    const g = proto.readLinkGrant(rumor, st.pendingLink.secret)
    if (!g) return
    if (!st.linked) {
      st.linked = { identity: g.identity, kickId: g.kick_id, kickName: g.kick_name, by: rumor.pubkey, at: Math.floor(Date.now() / 1000) }
      st.myDevices = [rumor.pubkey, this.devicePk]
    }
    if (st.linked.identity !== g.identity) return
    const hex = (s) => typeof s === 'string' && /^[0-9a-f]{64}$/.test(s)
    for (const c of Array.isArray(g.contacts) ? g.contacts : []) {
      // From my own phone, still read as carefully as a directory.
      if (!c || !hex(c.identity) || !proto.kickIdOk(c.kick_id) || !proto.kickNameOk(c.kick_name)) continue
      const old = st.contacts[c.identity] || {}
      st.contacts[c.identity] = {
        kickId: c.kick_id,
        kickName: c.kick_name,
        devices: (Array.isArray(c.devices) ? c.devices : []).filter(hex).slice(0, proto.MAX_DEVICES),
        directoryAt: old.directoryAt || 0,
        verified: !!c.verified,
        kickVerified: !!c.kick_verified,
        keyChanged: false,
      }
      // Read on the device that sent it: as fresh as this grant.
      if (c.kick_verified) st.contacts[c.identity].kickVerifiedAt = old.kickVerified && old.kickVerifiedAt ? old.kickVerifiedAt : Date.now()
      this.strangers.delete(c.identity)
      if (!st.pins[c.kick_id]) st.pins[c.kick_id] = c.identity
    }
    const t = nowS()
    for (const conv of Array.isArray(g.history) ? g.history : []) {
      if (!conv || !hex(conv.peer) || !st.contacts[conv.peer]) continue
      const list = (st.conversations[conv.peer] ||= [])
      for (const x of Array.isArray(conv.messages) ? conv.messages : []) {
        if (!x || !hex(x.id) || typeof x.text !== 'string' || proto.textChars(x.text) > proto.MAX_TEXT_CHARS || !Number.isSafeInteger(x.at)) continue
        if (list.some((y) => y.id === x.id) || this.isDeleted(x.id)) continue
        const replyTo = hex(x.reply_to) ? x.reply_to : null
        list.push({ id: x.id, mine: !!x.mine, text: x.text, at: Math.min(x.at, t + AT_SKEW), status: x.mine ? 'sent' : 'received', replyTo })
      }
      list.sort((a, b) => a.at - b.at)
      if (list.length > HISTORY_CAP) list.splice(0, list.length - HISTORY_CAP)
    }
    // Every part came: the link is done.
    st.pendingLink.parts[g.part || 0] = true
    if (Object.keys(st.pendingLink.parts).length >= (g.parts || 1)) st.pendingLink = null
    this.save(true)
    this.subscribeDirectories()
    this.refreshMine()
    this.changed('linked')
  }

  /** Forgets everything (a new device key next time). */
  async unlink() {
    this.stop()
    this.state = fresh()
    this.strangers.clear()
    this.state.deviceSk = bytesToHex(generateSecretKey())
    this.rotateKem()
    await this.save(true)
    this.start()
    this.changed('linked')
  }

  /** A new identity in this browser, for the Kick account signed in on kick.com ({ id, name }). */
  createIdentity(kick) {
    if (!kick || !proto.kickIdOk(kick.id) || !proto.kickNameOk(kick.name)) throw new Error('kick login')
    this.becomeHolder(bytesToHex(generateSecretKey()), kick.id, kick.name, [], 0)
  }

  /** An identity exported elsewhere (its text and password), for the same Kick account. */
  async importIdentity(text, password, kick) {
    const sk = proto.importKey(text, password)
    const identity = getPublicKey(sk)
    const events = this.pool ? await this.pool.query([proto.directoryFilterByIdentity([identity])]) : []
    let newest = null
    for (const e of events) {
      const p = proto.parseDirectory(e)
      if (p && p.identity === identity && (!newest || p.createdAt > newest.createdAt)) newest = p
    }
    if (kick && !(proto.kickIdOk(kick.id) && proto.kickNameOk(kick.name))) kick = null
    if (newest && kick && newest.directory.kick_id !== kick.id) throw new Error('other account')
    if (!newest && !kick) throw new Error('kick login')
    const d = newest?.directory
    if (d && d.devices.filter((x) => x.pk !== this.devicePk).length >= proto.MAX_DEVICES) throw new Error('too many devices')
    this.becomeHolder(bytesToHex(sk), d ? d.kick_id : kick.id, d ? d.kick_name : kick.name, d ? d.devices : [], newest ? newest.createdAt : 0)
    return identity
  }

  becomeHolder(identitySkHex, kickId, kickName, devices, at) {
    const st = this.state
    const identity = getPublicKey(hexToBytes(identitySkHex))
    if (st.linked && st.linked.identity !== identity) {
      // Another identity: the old one's conversations go.
      Object.assign(st, { contacts: {}, pins: {}, conversations: {}, unread: {} })
      this.strangers.clear()
    }
    // Another account: its bio has to carry its own code.
    if (!st.linked || st.linked.kickId !== kickId) st.ownProvenAt = 0
    const t = Math.floor(Date.now() / 1000)
    const me = this.devicePk
    const list = devices.filter((d) => d.pk !== me).map((d) => ({ pk: d.pk, name: d.name, added: d.added, kem: d.kem || null }))
    list.push({ pk: me, name: st.deviceName, added: t, kem: this.myKem })
    st.identitySk = identitySkHex
    st.linked = { identity, kickId, kickName, by: me, at: t, holder: true }
    st.myDeviceList = list
    st.myDevices = list.map((d) => d.pk)
    st.myKems = Object.fromEntries(list.filter((d) => d.kem).map((d) => [d.pk, d.kem]))
    st.myDirectoryAt = at
    st.directoryPublished = 0
    st.pendingLink = null
    this.save(true)
    this.publishDirectory(true)
    this.subscribeDirectories()
    this.changed('linked')
  }

  /** The own directory, signed here (when changed, or every few days). */
  publishDirectory(force) {
    const st = this.state
    if (!st.identitySk || !st.linked || !this.pool) return
    const t = Math.floor(Date.now() / 1000)
    const due = t - (st.directoryPublished || 0) >= 3 * 86400
    if (!force && !due) return
    const devices = st.myDeviceList.map((d) => (d.kem ? { pk: d.pk, name: d.name, added: d.added, kem: d.kem } : { pk: d.pk, name: d.name, added: d.added }))
    const ev = proto.directoryEvent(hexToBytes(st.identitySk), { kick_id: st.linked.kickId, kick_name: st.linked.kickName, devices, key: !!st.writeKey, relays: st.relays })
    st.myDirectoryAt = ev.created_at
    st.directoryPublished = t
    this.myDirectory = ev
    this.save()
    this.pool.publish(ev).catch(() => {})
    // Found by everyone: also on the default relays the user left out.
    if (due) for (const url of DEFAULT_RELAYS) if (!st.relays.some((u) => sameRelay(u, url))) this.publishOnce(url, [ev]).catch(() => {})
  }

  exportIdentity(password) {
    if (!this.state.identitySk) throw new Error('no key')
    if (String(password || '').length < 10) throw new Error('short password')
    return proto.exportKey(hexToBytes(this.state.identitySk), password)
  }

  async refreshMine() {
    const st = this.state
    if (!st.linked || !this.pool) return
    const events = await this.pool.query([proto.directoryFilterByIdentity([st.linked.identity])])
    for (const e of events) {
      const p = proto.parseDirectory(e)
      if (p) this.applyDirectory(p, false)
    }
  }

  /** A directory taken in. `pin`: the user's own doing (looked up, wrote to, accepted): kept as a
   *  contact and pinned for its Kick account when no one is yet; otherwise a stranger stays in memory. */
  applyDirectory(p, changed, pin = false) {
    const st = this.state
    if (st.linked && p.identity === st.linked.identity && st.identitySk) {
      // Another device holding the key changed it: its devices are taken (this one kept).
      if (p.createdAt > st.myDirectoryAt) {
        const me = this.devicePk
        const kem = this.myKem
        const list = p.directory.devices.map((d) => ({ pk: d.pk, name: d.name, added: d.added, kem: d.kem || null }))
        const missing = !list.some((d) => d.pk === me)
        if (missing) list.push({ pk: me, name: st.deviceName, added: Math.floor(Date.now() / 1000), kem })
        const stale = list.some((d) => d.pk === me && d.kem !== kem)
        for (const d of list) if (d.pk === me) d.kem = kem
        st.myDeviceList = list.slice(0, proto.MAX_DEVICES)
        st.myDevices = st.myDeviceList.map((d) => d.pk)
        st.myKems = Object.fromEntries(st.myDeviceList.filter((d) => d.kem).map((d) => [d.pk, d.kem]))
        st.myDirectoryAt = p.createdAt
        this.save()
        if (missing || stale) this.publishDirectory(true)
      }
      return null
    }
    if (st.linked && p.identity === st.linked.identity) {
      if (p.createdAt >= st.myDirectoryAt) {
        st.myDevices = p.directory.devices.map((d) => d.pk)
        st.myKems = Object.fromEntries(p.directory.devices.filter((d) => d.kem).map((d) => [d.pk, d.kem]))
        st.myDirectoryAt = p.createdAt
        st.linked.kickName = p.directory.kick_name
        // My key not in it (yet): the holder is asked to put it in.
        if (st.myDevices.includes(this.devicePk) && st.myKems[this.devicePk] !== this.myKem) setTimeout(() => this.offerKem(false), 0)
        // The phone took this device off its list: unlinked.
        if (!st.myDevices.includes(this.devicePk)) {
          this.changed('removed')
        }
        this.save()
      }
      return null
    }
    const key = p.identity
    const kid = p.directory.kick_id
    const name = p.directory.kick_name
    const pinnedOther = !!st.pins[kid] && st.pins[kid] !== key
    let c = pin ? this.keep(key) : this.contactOf(key)
    if (!c) {
      c = { ...blank(), kickId: kid, kickName: name }
      if (pin) {
        st.contacts[key] = c
        this.subscribeDirectories()
      } else this.rememberStranger(key, c)
    }
    if (pin && !st.pins[kid]) st.pins[kid] = key
    if (p.createdAt >= c.directoryAt) {
      // Another Kick account or name than the one proven: the proof doesn't carry over.
      const renamed = c.kickId !== kid || String(c.kickName || '').toLowerCase() !== name.toLowerCase()
      if (renamed && c.kickVerified) {
        c.kickVerified = false
        delete c.kickVerifiedAt
        c.keyChanged = true
      }
      if (c.kickId !== kid && st.pins[c.kickId] === key) delete st.pins[c.kickId]
      c.kickId = kid
      c.kickName = name
      c.devices = p.directory.devices.map((d) => d.pk)
      c.kems = Object.fromEntries(p.directory.devices.filter((d) => d.kem).map((d) => [d.pk, d.kem]))
      c.directoryAt = p.createdAt
      c.keyRequired = p.directory.key === true
      // The relays they read (their wraps are left there too).
      const relays = Array.isArray(p.directory.relays) ? p.directory.relays : []
      if (relays.length) c.relays = relays
      else delete c.relays
    }
    if (changed || pinnedOther) {
      c.keyChanged = true
      c.verified = false
      c.kickVerified = false
    }
    this.save()
    this.changed('contacts')
    return view(key, c)
  }

  /** Their newest directory from the relays, taken in (`pin`: the user's own doing). */
  async lookupIdentity(identity, pin = false) {
    if (!this.pool) return
    const events = await this.pool.query([proto.directoryFilterByIdentity([identity])])
    let best = null
    for (const e of events) {
      const p = proto.parseDirectory(e)
      if (p && p.identity === identity && (!best || p.createdAt > best.createdAt)) best = p
    }
    if (best) this.applyDirectory(best, false, pin)
    this.subscribeDirectories()
  }

  /** The KCIKTV user behind a Kick account (its id from kick.com), the user looking them up: only the
   *  identity whose code is in the account's bio (`bio`, as kick.com shows it now). → their contact,
   *  { unproven: true } (claimed, but no claimant's code in the bio: nobody to write to), or null (no one). */
  async findKickUser(kickId, bio) {
    if (!this.pool || !proto.kickIdOk(kickId)) return null
    const me = this.state.linked?.identity
    const events = await this.pool.query([proto.directoryFilterByKick(kickId)])
    const newest = new Map()
    for (const e of events) {
      const p = proto.parseDirectory(e)
      if (!p || p.directory.kick_id !== kickId || p.identity === me) continue
      const old = newest.get(p.identity)
      if (!old || p.createdAt > old.createdAt) newest.set(p.identity, p)
    }
    if (!newest.size) return null
    // Claims nobody proved are no one: anyone can sign a claim, so writing to one could reach someone else.
    const chosen = bio ? [...newest.values()].find((p) => proto.bioHasCode(bio, proto.bioCode(p.identity, kickId))) : null
    if (!chosen) return { unproven: true }
    const pin = this.state.pins[kickId]
    const changed = !!pin && pin !== chosen.identity
    // The user looked them up: trusted first for the account.
    this.applyDirectory(chosen, changed, true)
    this.markKickVerified(chosen.identity)
    this.release(chosen.identity)
    this.subscribeDirectories()
    return view(chosen.identity, this.contactOf(chosen.identity))
  }

  /** Why nothing may go to `peer` now: 'not proven' (my bio), 'peer not proven' (theirs), or null. */
  sendBlock(peer) {
    if (!this.ownProven()) return 'not proven'
    if (!this.contactOf(peer)?.kickVerified) return 'peer not proven'
    return null
  }

  async send(peer, text, replyTo) {
    const st = this.state
    if (!st.linked) throw new Error('not linked')
    // Both accounts proven by their Kick bios, or nothing goes.
    const block = this.sendBlock(peer)
    if (block) throw new Error(block)
    // Writing to a stranger (a request answered by writing) keeps them.
    const c = this.keep(peer)
    if (!c) throw new Error('unknown contact')
    this.pinIfFree(peer)
    const seen = new Set()
    const recipients = [...this.contactTargets(peer), ...this.ownTargets()].filter((r) => !seen.has(r.pk) && seen.add(r.pk))
    if (!recipients.length) throw new Error('no devices')
    const out = proto.sealMessage(this.sk, st.linked.identity, peer, text, replyTo, recipients, c.theirKey || null)
    const msg = { id: out.id, mine: true, text, at: out.createdAt, status: 'pending', replyTo: replyTo || null }
    ;(st.conversations[peer] ||= []).push(msg)
    c.accepted = true
    this.save()
    this.changed({ type: 'message', peer, message: msg })
    this.release(peer)
    // Also on the relays their directory names: one taking it there counts as sent.
    const extra = this.alsoToPeer(peer, out.wraps)
    const results = await Promise.all(out.wraps.map((w) => this.pool.publish(w.event)))
    let taken = new Set()
    if (!out.wraps.every((w, i) => results[i] || !c.devices.includes(w.to))) taken = await extra
    const onRelay = (w, i) => results[i] || taken.has(w.event.id)
    // On a relay: their sleeping phones are woken (those that told us where).
    out.wraps.forEach((w, i) => {
      if (onRelay(w, i) && c.devices.includes(w.to)) this.wake(peer, w.to)
    })
    // Delivered when the peer's devices got theirs.
    const peerOk = out.wraps.every((w, i) => onRelay(w, i) || !c.devices.includes(w.to))
    this.setStatus(peer, msg.id, peerOk ? 'sent' : 'failed')
    return msg
  }

  // ---- push wakes (UnifiedPush endpoints of contacts' phones)

  /** A contact's device tells where to wake it (or stops). */
  onPush(p) {
    const st = this.state
    const me = st.linked.identity
    if (p.to !== me || p.senderIdentity === me) return
    const c = st.contacts[p.senderIdentity]
    if (!c || !c.devices.includes(p.senderDevice)) return
    // Only those who may write get woken: a stranger can't make this browser POST anywhere.
    if (p.url && !this.mayWrite(p.senderIdentity)) return
    c.push ||= {}
    if (p.url) c.push[p.senderDevice] = p.url
    else delete c.push[p.senderDevice]
    this.save()
  }

  /** An empty POST to the device's endpoint (unless it was woken just now). Woken even when it
   *  looked online: it may have closed a moment ago (an open app ignores it). */
  wake(peer, device) {
    const url = this.state.contacts[peer]?.push?.[device]
    if (!url || !proto.pushUrlOk(url) || !this.mayWrite(peer)) return
    const t = Math.floor(Date.now() / 1000)
    this.woke ||= new Map()
    if (t - (this.woke.get(url) || 0) < 20) return
    this.woke.set(url, t)
    fetch(url, { method: 'POST', body: '1', mode: 'no-cors', credentials: 'omit', cache: 'no-store', referrerPolicy: 'no-referrer' }).catch(() => {})
  }

  // ---- ML-KEM keys (post-quantum wraps)

  /** A new key when the newest is a week old; ones past their keep time go (one always stays). */
  rotateKem() {
    const st = this.state
    const t = Math.floor(Date.now() / 1000)
    const last = st.kemKeys[st.kemKeys.length - 1]
    const due = !last || t - last.created >= proto.KEM_ROTATE
    if (due) st.kemKeys.push(proto.newKem(t))
    st.kemKeys = st.kemKeys.filter((k, i, a) => i === a.length - 1 || t - k.created < proto.KEM_KEEP)
    if (due) this.save()
    this.offerKem(due)
    return due
  }

  get myKem() {
    const k = this.state.kemKeys[this.state.kemKeys.length - 1]
    return k ? proto.kemPublic(k) : null
  }

  /** The own directory should carry this device's current key: signed here, or asked of a holder. */
  offerKem(force) {
    const st = this.state
    if (!st.linked) return
    const kem = this.myKem
    if (st.identitySk) {
      const me = st.myDeviceList.find((d) => d.pk === this.devicePk)
      if (me && me.kem !== kem) {
        me.kem = kem
        this.publishDirectory(true)
      }
      return
    }
    if (st.myKems[this.devicePk] === kem && !force) return
    if (!this.pool || Date.now() - (st.kemSentAt || 0) < 3600_000) return
    const others = this.ownTargets()
    if (!others.length) return
    st.kemSentAt = Date.now()
    this.save()
    for (const w of proto.sealControl(this.sk, st.linked.identity, st.linked.identity, { t: 'device_kem', kem }, others)) this.pool.publish(w.event).catch(() => {})
  }

  /** A device of mine that can't sign the directory sends its key: in it goes (when this one can). */
  onDeviceKem(d) {
    const st = this.state
    if (!d || !st.identitySk || d.senderIdentity !== st.linked.identity) return
    const e = st.myDeviceList.find((x) => x.pk === d.senderDevice)
    if (!e || e.kem === d.kem) return
    e.kem = d.kem
    this.publishDirectory(true)
  }

  contactTargets(peer) {
    const c = this.contactOf(peer)
    return c ? c.devices.map((pk) => ({ pk, kem: c.kems?.[pk] || null })) : []
  }

  ownTargets() {
    const st = this.state
    const me = this.devicePk
    return st.myDevices.filter((d) => d !== me).map((pk) => ({ pk, kem: st.myKems?.[pk] || null }))
  }

  /** A panel is on screen (or none is). */
  setPresent(on) {
    if (this.present === on) return
    this.present = on
    if (!on) this.leftAt = Math.floor(Date.now() / 1000)
    const t = Math.floor(Date.now() / 1000)
    for (const [peer, at] of this.watchers) {
      if (t - at < 330) this.sendPresence(peer, false)
      else this.watchers.delete(peer)
    }
    if (on && this.watching) this.sendPresence(this.watching, true)
  }

  /** The chat open now (null: none): only its presence is asked for. */
  watch(peer) {
    if (this.watching === peer) return
    this.watching = peer
    if (peer) this.sendPresence(peer, true)
  }

  /** Called every minute: the open chat's presence is asked again before it goes stale. */
  tick() {
    this.rotateKem()
    this.publishDirectory(false)
    if (this.watching && Date.now() - this.askedAt > 235_000) this.sendPresence(this.watching, true)
  }

  presenceOf(peer) {
    const t = Math.floor(Date.now() / 1000)
    const devs = this.presence.get(peer)
    const online = !this.state.hidePresence && !!devs && [...devs.values()].some((d) => d.online && t - d.at < 330)
    return { online, lastSeen: this.state.hidePresence ? 0 : this.state.contacts[peer]?.lastSeen || 0 }
  }

  sendPresence(peer, ask) {
    const st = this.state
    if (st.hidePresence || !st.linked || !this.pool) return
    const c = st.contacts[peer]
    if (!c || !c.devices.length) return
    if (ask) this.askedAt = Date.now()
    const t = Math.floor(Date.now() / 1000)
    const p = { online: this.present, seen: this.present ? t : this.leftAt, ask }
    for (const w of proto.sealPresence(this.sk, st.linked.identity, peer, p, this.contactTargets(peer))) this.pool.publish(w.event).catch(() => {})
  }

  onPresence(wrap) {
    // Checked before it counts as seen (as for messages).
    if (!wrap || !proto.verifyEvent(wrap) || this.ephSeen.includes(wrap.id)) return
    this.ephSeen.push(wrap.id)
    if (this.ephSeen.length > 256) this.ephSeen.shift()
    const st = this.state
    if (!st.linked || st.hidePresence) return
    let p
    try {
      p = proto.openPresence(this.sk, wrap, this.state.kemKeys)
    } catch {
      return
    }
    if (p.to !== st.linked.identity || p.senderIdentity === st.linked.identity) return
    const peer = p.senderIdentity
    const c = st.contacts[peer]
    if (!c || !c.devices.includes(p.senderDevice) || !this.mayWrite(peer)) return
    const t = Math.floor(Date.now() / 1000)
    if (!this.presence.has(peer)) this.presence.set(peer, new Map())
    this.presence.get(peer).set(p.senderDevice, { online: p.control.online, at: t })
    const seen = p.control.online ? t : Math.min(p.control.seen, t)
    if (seen > (c.lastSeen || 0)) {
      c.lastSeen = seen
      this.save()
    }
    this.changed({ type: 'presence', peer, ...this.presenceOf(peer) })
    if (p.control.ask) {
      this.watchers.set(peer, t)
      if (t - (this.replied.get(peer) || 0) >= 20) {
        this.replied.set(peer, t)
        this.sendPresence(peer, false)
      }
    }
  }

  /** A contact's Kick bio as kick.com shows it now: proven when it carries their code, unproven when
   *  it doesn't (the code has to stay there). Messages held from them come in once proven. */
  checkBio(peer, bio) {
    const c = this.contactOf(peer)
    if (!c || !proto.kickIdOk(c.kickId)) return false
    const was = !!c.kickVerified
    if (!proto.bioHasCode(String(bio || ''), proto.bioCode(peer, c.kickId))) {
      if (was) {
        c.kickVerified = false
        this.save()
        this.changed('contacts')
      }
      return false
    }
    this.markKickVerified(peer)
    this.changed('contacts')
    this.release(peer)
    // A stranger's held messages are a request now that they are proven: shown (and told once).
    if (!was && !this.knows(peer) && this.state.requests[peer]?.length) this.changed({ type: 'request', peer, proven: true })
    return true
  }

  /** Their code was in their bio just now: proven, and trusted for the Kick account. */
  markKickVerified(peer) {
    const c = this.contactOf(peer)
    if (!c) return
    c.kickVerified = true
    c.kickVerifiedAt = Date.now()
    if (proto.kickIdOk(c.kickId)) this.state.pins[c.kickId] = peer
    this.save()
  }

  /** This user's own Kick bio as kick.com shows it now: without the code nothing is sent or let in.
   *  Proven, what was held from proven contacts comes in. */
  checkOwnBio(bio) {
    const code = this.myKickCode()
    if (!code) return false
    const st = this.state
    const proven = proto.bioHasCode(String(bio || ''), code)
    const was = this.ownProven()
    st.ownProvenAt = proven ? Date.now() : 0
    this.save()
    if (proven !== was) this.changed('proof')
    if (proven && !was) for (const peer of Object.keys(st.requests)) this.release(peer)
    return proven
  }

  /** This user's own code (the phone shows the same). */
  myKickCode() {
    const l = this.state.linked
    return l && l.kickId > 0 ? proto.bioCode(l.identity, l.kickId) : null
  }

  snapshot() {
    const st = this.state
    const conversations = Object.entries(st.contacts)
      .map(([identity, c]) => {
        const list = st.conversations[identity] || []
        const prefs = this.chatPrefs(identity)
        return { ...view(identity, c), last: list[list.length - 1] || null, unread: st.unread[identity] || 0, prefs, muted: this.isMuted(identity), blocked: (st.blocked || []).includes(identity) }
      })
      .filter((c) => c.last || c.prefs.pinnedAt)
      .sort((a, b) => (b.prefs.pinnedAt || 0) - (a.prefs.pinnedAt || 0) || (b.last?.at || 0) - (a.last?.at || 0))
    return {
      linked: st.linked,
      deviceName: st.deviceName,
      devicePk: this.devicePk,
      relays: { up: this.relayUp, total: this.relayTotal },
      conversations,
      // Muted chats do not count (as in WhatsApp); marked unread ones count one.
      unread: conversations.reduce((a, c) => a + (c.muted ? 0 : c.unread || (c.prefs.markedUnread ? 1 : 0)), 0),
      requests: this.requests(),
      // Only a directory signed after the link counts: an older one never listed this device.
      removed: !!st.linked && !st.identitySk && st.myDirectoryAt > st.linked.at && !st.myDevices.includes(this.devicePk),
      holder: !!st.identitySk,
      // My bio carried my code when last read (else nothing is sent or let in).
      ownProven: this.ownProven(),
      saveError: this.saveError,
    }
  }

  contact(peer) {
    const c = this.contactOf(peer)
    return c ? { ...view(peer, c), prefs: this.chatPrefs(peer), muted: this.isMuted(peer), blocked: (this.state.blocked || []).includes(peer) } : null
  }

  messages(peer) {
    return this.state.conversations[peer] || []
  }

  /** Read here: their messages count read; "read" goes to them (unless off) and my other devices. */
  markRead(peer) {
    const st = this.state
    const ids = []
    for (const m of st.conversations[peer] || []) {
      if (!m.mine && m.status === 'received') {
        m.status = 'read'
        ids.push(m.id)
      }
    }
    let had = !!st.unread[peer]
    if (had) delete st.unread[peer]
    if (st.chatPrefs?.[peer]?.markedUnread) {
      delete st.chatPrefs[peer].markedUnread
      had = true
    }
    if (had || ids.length) {
      this.save()
      this.changed('read')
    }
    if (ids.length) this.sendReceipt(peer, true, ids.slice(-60), !st.hideReadReceipts)
  }

  /** Deleted here, and they are a stranger again: their next message is a request (or dropped). */
  deleteConversation(peer) {
    this.tombstone((this.state.conversations[peer] || []).map((m) => m.id))
    delete this.state.conversations[peer]
    delete this.state.requests[peer]
    delete this.state.unread[peer]
    if (this.state.chatPrefs) delete this.state.chatPrefs[peer]
    const c = this.state.contacts[peer]
    if (c) {
      c.accepted = false
      c.verified = false
      c.keyStrikes = 0
    }
    this.save()
    this.changed('contacts')
  }

  chatPrefs(peer) {
    return { ...(this.state.chatPrefs?.[peer] || {}) }
  }

  isMuted(peer) {
    const u = this.state.chatPrefs?.[peer]?.mutedUntil || 0
    return u === -1 || u > Date.now()
  }

  /** Whether a message from them may make a sound / show a notification. */
  alerts(peer) {
    return !this.isMuted(peer) && !(this.state.blocked || []).includes(peer)
  }

  /** mutedUntil: ms time, -1 always, 0 off; pinned, noSound, markedUnread: booleans. */
  setChatPrefs(peer, patch) {
    const st = this.state
    st.chatPrefs ||= {}
    const p = { ...(st.chatPrefs[peer] || {}) }
    if (patch.mutedUntil !== undefined) {
      const u = Number(patch.mutedUntil) || 0
      if (u === -1 || u > Date.now()) p.mutedUntil = u
      else delete p.mutedUntil
    }
    if (patch.pinned !== undefined) {
      if (patch.pinned) p.pinnedAt = p.pinnedAt || Date.now()
      else delete p.pinnedAt
    }
    if (patch.noSound !== undefined) {
      if (patch.noSound) p.noSound = true
      else delete p.noSound
    }
    if (patch.markedUnread !== undefined) {
      if (patch.markedUnread) p.markedUnread = true
      else delete p.markedUnread
    }
    if (Object.keys(p).length) st.chatPrefs[peer] = p
    else delete st.chatPrefs[peer]
    this.save()
    this.changed('contacts')
    return this.chatPrefs(peer)
  }

  /** Blocked: nothing from them comes in (here and on my other devices); unblocked again. */
  block(peer, on) {
    const st = this.state
    const list = new Set(st.blocked || [])
    if (on === list.has(peer)) return
    if (on) {
      list.add(peer)
      delete st.requests[peer]
    } else list.delete(peer)
    st.blocked = [...list]
    st.privacyAt = Math.floor(Date.now() / 1000)
    this.save()
    this.tellPrivacy()
    this.changed('contacts')
  }

  /** The messages go (here), the chat and the contact stay. */
  clearConversation(peer) {
    const st = this.state
    this.tombstone((st.conversations[peer] || []).map((m) => m.id))
    if (st.conversations[peer]) st.conversations[peer] = []
    delete st.unread[peer]
    if (st.chatPrefs?.[peer]) delete st.chatPrefs[peer].markedUnread
    this.save()
    this.changed('contacts')
  }

  /** One message deleted here only. */
  deleteMessage(peer, id) {
    const st = this.state
    const list = st.conversations[peer]
    if (!list) return
    const i = list.findIndex((m) => m.id === id)
    if (i < 0) return
    const [m] = list.splice(i, 1)
    this.tombstone([m.id])
    if (!m.mine && m.status === 'received' && st.unread[peer]) st.unread[peer] = Math.max(0, st.unread[peer] - 1) || undefined
    if (!st.unread[peer]) delete st.unread[peer]
    this.save()
    this.changed('contacts')
  }

  safetyCode(peer) {
    if (!this.state.linked) return null
    return proto.safetyCode(this.state.linked.identity, peer)
  }

  setVerified(peer, on) {
    const c = on ? this.keep(peer) : this.state.contacts[peer]
    if (!c) return
    c.verified = on
    if (on) {
      c.keyChanged = false
      this.state.pins[c.kickId] = peer
    }
    this.save()
    this.changed('contacts')
    if (on) this.release(peer)
  }
}
