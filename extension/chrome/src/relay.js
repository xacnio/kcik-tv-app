// Nostr relay pool, the counterpart of kciktv-messenger's relay.rs: one WebSocket per relay,
// reconnect with backoff, subscriptions replayed after a reconnect, publishes settled by OK.
// Backup relays join while the user's own are mostly down, and leave once they are back.

import { verifyEvent } from 'nostr-tools'
import { sameRelay } from './relayurl.js'

const BACKOFF_MAX = 60_000
const PING_EVERY = 25_000
/** How often the watchdog looks at the user's relays. */
const WATCH_EVERY = 15_000

/** Joined by every client while its own list is mostly down (the same for everyone, so two users
 *  whose lists both fail still meet here). Never saved in the user's list. */
export const BACKUP_RELAYS = ['wss://nostr.mom', 'wss://relay.nostr.band', 'wss://offchain.pub', 'wss://nostr-pub.wellorder.net', 'wss://relay.snort.social']
/** At most this many relays of someone else's list are written to (their directory may say more). */
export const MAX_PEER_RELAYS = 4
/** The backups join after the user's relays were this long mostly down (seconds) … */
export const BACKUP_AFTER = 120
/** … and leave after they were up again this long. */
export const BACKUP_UNTIL = 600

/** One look of the watchdog. `w` ({ lowSince, fineSince }) is kept between looks; `own`: how many
 *  relays the user has, `ownUp`: how many of them are connected, `on`: backups on now.
 *  → true (turn the backups on), false (turn them off) or null (leave them). */
export function watchStep(w, { now, own, ownUp, on }) {
  const need = Math.min(2, own)
  if (ownUp < need) {
    w.fineSince = null
    if (w.lowSince == null) w.lowSince = now
    if (!on && now - w.lowSince >= BACKUP_AFTER) return true
  } else {
    w.lowSince = null
    if (w.fineSince == null) w.fineSince = now
    if (on && now - w.fineSince >= BACKUP_UNTIL) return false
  }
  return null
}

export class Pool {
  /** onEvent(subId, event, relayUrl); onStatus(up, total); onEose(subId, relayUrl); onOpen(relayUrl).
   *  `backups`: relays (those not among `urls`) connected only while the user's are mostly down. */
  constructor(urls, { onEvent, onStatus, onEose, onOpen, backups = [] } = {}) {
    this.own = [...new Set(urls)]
    this.backups = [...new Set(backups)].filter((b) => !this.own.some((u) => sameRelay(u, b)))
    this.urls = [...this.own, ...this.backups]
    this.onEvent = onEvent || (() => {})
    this.onStatus = onStatus || (() => {})
    this.onEose = onEose || (() => {})
    this.onOpen = onOpen || (() => {})
    this.subs = new Map()
    this.pending = new Map() // event id → { event, resolve, fails, timer }
    this.relays = new Map()
    this.queries = new Map()
    this.closed = false
    this.backupsOn = false
    this.watch = { lowSince: null, fineSince: null }
    for (const url of this.own) this.connect(url, 0)
    this.watchTimer = this.backups.length ? setInterval(() => this.watchTick(), WATCH_EVERY) : null
  }

  get up() {
    let n = 0
    for (const r of this.relays.values()) if (r.ws && r.ws.readyState === WebSocket.OPEN) n++
    return n
  }

  /** Relays in use: the user's, and the backups while they are on. */
  get active() {
    return this.own.length + (this.backupsOn ? this.backups.length : 0)
  }

  isUp(url) {
    const r = this.relays.get(url)
    return !!r && !!r.ws && r.ws.readyState === WebSocket.OPEN
  }

  /** How many of the user's own relays are connected. */
  get ownUp() {
    return this.own.filter((u) => this.isUp(u)).length
  }

  /** Every relay in use and whether it is connected: [{ url, up, backup }], the user's first. */
  relayStatus() {
    const list = this.own.map((url) => ({ url, up: this.isUp(url), backup: false }))
    if (this.backupsOn) for (const url of this.backups) list.push({ url, up: this.isUp(url), backup: true })
    return list
  }

  status() {
    this.onStatus(this.up, this.active)
  }

  /** Connects the backups (or lets them go). */
  setBackups(on) {
    on = !!on
    if (this.closed || on === this.backupsOn) return
    this.backupsOn = on
    for (const url of this.backups) {
      if (on) this.connect(url, 0)
      else this.drop(url)
    }
    this.status()
  }

  /** The watchdog: backups on after the user's relays were mostly down a while, off once they are back. */
  watchTick(now = Math.floor(Date.now() / 1000)) {
    if (this.closed) return
    const flip = watchStep(this.watch, { now, own: this.own.length, ownUp: this.ownUp, on: this.backupsOn })
    if (flip !== null) this.setBackups(flip)
  }

  /** A relay closed for good (a backup no longer needed). */
  drop(url) {
    const r = this.relays.get(url)
    if (!r) return
    this.relays.delete(url)
    clearInterval(r.ping)
    try {
      r.ws.close()
    } catch {}
  }

  connect(url, attempt) {
    if (this.closed) return
    // A backup waits until it is needed.
    if (!this.own.includes(url) && !this.backupsOn) return
    const old = this.relays.get(url)
    if (old && old.ws && (old.ws.readyState === WebSocket.OPEN || old.ws.readyState === 0)) return
    let ws
    try {
      ws = new WebSocket(url)
    } catch {
      return this.retry(url, attempt)
    }
    const r = { ws, ping: null, attempt }
    this.relays.set(url, r)
    ws.onopen = () => {
      if (this.relays.get(url) !== r) return
      r.attempt = 0
      for (const [id, filters] of this.subs) this.sendTo(ws, ['REQ', id, ...filters])
      // What no relay took yet goes here too.
      for (const p of this.pending.values()) this.sendTo(ws, ['EVENT', p.event])
      // Traffic now and then keeps the socket (and the extension's worker) awake.
      r.ping = setInterval(() => this.sendTo(ws, ['REQ', 'ka', { ids: ['0'.repeat(64)], limit: 1 }]), PING_EVERY)
      this.status()
      this.onOpen(url)
    }
    ws.onmessage = (m) => this.onMessage(url, m.data)
    ws.onclose = () => {
      clearInterval(r.ping)
      this.status()
      if (this.relays.get(url) === r) this.retry(url, r.attempt + 1)
    }
    ws.onerror = () => {}
  }

  retry(url, attempt) {
    if (this.closed) return
    const delay = Math.min(BACKOFF_MAX, 1000 * 2 ** Math.min(attempt, 6))
    setTimeout(() => this.connect(url, attempt), delay)
  }

  sendTo(ws, msg) {
    if (ws && ws.readyState === WebSocket.OPEN) {
      try {
        ws.send(JSON.stringify(msg))
        return true
      } catch {}
    }
    return false
  }

  /** An event to one relay of the pool (when it is connected), nothing waited for. */
  sendEvent(url, event) {
    return this.sendTo(this.relays.get(url)?.ws, ['EVENT', event])
  }

  onMessage(url, data) {
    let msg
    try {
      msg = JSON.parse(data)
    } catch {
      return
    }
    if (!Array.isArray(msg)) return
    switch (msg[0]) {
      case 'EVENT':
        if (msg[1] === 'ka' || !msg[2] || typeof msg[2] !== 'object') break
        // A relay's word is not proof: a forged event with a real id would shadow the real one.
        if (!verifyEvent(msg[2])) break
        if (this.queries.has(msg[1])) {
          const q = this.queries.get(msg[1])
          if (q.events.size < 500) q.events.set(msg[2].id, msg[2])
        }
        else this.onEvent(msg[1], msg[2], url)
        break
      case 'EOSE':
        if (msg[1] === 'ka') this.sendTo(this.relays.get(url)?.ws, ['CLOSE', 'ka'])
        else if (this.queries.has(msg[1])) {
          const q = this.queries.get(msg[1])
          q.done.add(url)
          // Every relay answered; or every open one did, with a moment for the rest to come up.
          if (q.done.size >= this.active) q.finish()
          else if (q.done.size >= Math.max(1, this.up)) {
            clearTimeout(q.grace)
            q.grace = setTimeout(() => q.done.size >= Math.max(1, this.up) && q.finish(), 1500)
          }
        } else this.onEose(msg[1], url)
        break
      case 'OK': {
        const p = this.pending.get(msg[1])
        if (!p) break
        const ok = msg[2] === true || /duplicate/i.test(String(msg[3] || ''))
        if (ok) {
          clearTimeout(p.timer)
          this.pending.delete(msg[1])
          p.resolve(true)
        } else if (++p.fails >= this.active) {
          clearTimeout(p.timer)
          this.pending.delete(msg[1])
          p.resolve(false)
        }
        break
      }
      default:
        break
    }
  }

  subscribe(id, filters) {
    this.subs.set(id, filters)
    for (const r of this.relays.values()) this.sendTo(r.ws, ['REQ', id, ...filters])
  }

  unsubscribe(id) {
    this.subs.delete(id)
    for (const r of this.relays.values()) this.sendTo(r.ws, ['CLOSE', id])
  }

  /** Resolves true once a relay took it, false when none did within `timeout`. Sent to the relays
   *  open now, and to each that comes up meanwhile. */
  publish(event, timeout = 20_000) {
    return new Promise((resolve) => {
      const timer = setTimeout(() => {
        this.pending.delete(event.id)
        resolve(false)
      }, timeout)
      this.pending.set(event.id, { event, resolve, fails: 0, timer })
      for (const r of this.relays.values()) this.sendTo(r.ws, ['EVENT', event])
    })
  }

  /** Every event matching `filters` the relays have, until each answered EOSE or `timeout`. */
  query(filters, timeout = 6000) {
    const id = 'q' + Math.random().toString(36).slice(2, 10)
    return new Promise((resolve) => {
      const q = { events: new Map(), done: new Set() }
      q.finish = () => {
        if (!this.queries.has(id)) return
        clearTimeout(q.timer)
        clearTimeout(q.grace)
        this.queries.delete(id)
        this.unsubscribe(id)
        resolve([...q.events.values()])
      }
      q.timer = setTimeout(q.finish, timeout)
      this.queries.set(id, q)
      this.subscribe(id, filters)
    })
  }

  close() {
    this.closed = true
    clearInterval(this.watchTimer)
    for (const r of this.relays.values()) {
      clearInterval(r.ping)
      try {
        r.ws.close()
      } catch {}
    }
    this.relays.clear()
    for (const p of this.pending.values()) {
      clearTimeout(p.timer)
      p.resolve(false)
    }
    this.pending.clear()
    this.status()
  }
}

/** Events left on a relay outside the pool (someone else's): one connection, sent, closed after the
 *  relay answered each or `wait` (ms) passed. → the ids it took (accepted, or it had them). */
export function publishOnce(url, events, wait = 6000, connectTimeout = 10_000) {
  return new Promise((resolve) => {
    const taken = []
    const ids = new Set(events.map((e) => e.id))
    const answered = new Set()
    let ws = null
    let timer = null
    let done = false
    const finish = () => {
      if (done) return
      done = true
      clearTimeout(timer)
      try {
        ws && ws.close()
      } catch {}
      resolve(taken)
    }
    if (!ids.size) return finish()
    try {
      ws = new WebSocket(url)
    } catch {
      return finish()
    }
    timer = setTimeout(finish, connectTimeout)
    ws.onopen = () => {
      clearTimeout(timer)
      for (const e of events) {
        try {
          ws.send(JSON.stringify(['EVENT', e]))
        } catch {
          return finish()
        }
      }
      timer = setTimeout(finish, wait)
    }
    ws.onmessage = (m) => {
      let msg
      try {
        msg = JSON.parse(m.data)
      } catch {
        return
      }
      if (!Array.isArray(msg) || msg[0] !== 'OK' || !ids.has(msg[1]) || answered.has(msg[1])) return
      answered.add(msg[1])
      if (msg[2] === true || String(msg[3] || '').startsWith('duplicate')) taken.push(msg[1])
      if (answered.size >= ids.size) finish()
    }
    ws.onclose = finish
    ws.onerror = () => {}
  })
}
