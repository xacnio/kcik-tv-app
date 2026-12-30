// Nostr relay pool, the counterpart of kciktv-messenger's relay.rs: one WebSocket per relay,
// reconnect with backoff, subscriptions replayed after a reconnect, publishes settled by OK.

import { verifyEvent } from 'nostr-tools'

const BACKOFF_MAX = 60_000
const PING_EVERY = 25_000

export class Pool {
  /** onEvent(subId, event, relayUrl); onStatus(up, total); onEose(subId, relayUrl). */
  constructor(urls, { onEvent, onStatus, onEose } = {}) {
    this.urls = [...new Set(urls)]
    this.onEvent = onEvent || (() => {})
    this.onStatus = onStatus || (() => {})
    this.onEose = onEose || (() => {})
    this.subs = new Map()
    this.pending = new Map() // event id → { resolve, oks, fails, timer }
    this.relays = new Map()
    this.queries = new Map()
    this.closed = false
    for (const url of this.urls) this.connect(url, 0)
  }

  get up() {
    let n = 0
    for (const r of this.relays.values()) if (r.ws && r.ws.readyState === WebSocket.OPEN) n++
    return n
  }

  status() {
    this.onStatus(this.up, this.urls.length)
  }

  connect(url, attempt) {
    if (this.closed) return
    let ws
    try {
      ws = new WebSocket(url)
    } catch {
      return this.retry(url, attempt)
    }
    const r = { ws, ping: null, attempt }
    this.relays.set(url, r)
    ws.onopen = () => {
      r.attempt = 0
      for (const [id, filters] of this.subs) this.sendTo(ws, ['REQ', id, ...filters])
      // Traffic now and then keeps the socket (and the extension's worker) awake.
      r.ping = setInterval(() => this.sendTo(ws, ['REQ', 'ka', { ids: ['0'.repeat(64)], limit: 1 }]), PING_EVERY)
      this.status()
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
          if (q.done.size >= this.urls.length) q.finish()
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
        } else if (++p.fails >= this.urls.length) {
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

  /** Resolves true once a relay took it, false when none did within `timeout`. */
  publish(event, timeout = 20_000) {
    return new Promise((resolve) => {
      const timer = setTimeout(() => {
        this.pending.delete(event.id)
        resolve(false)
      }, timeout)
      this.pending.set(event.id, { resolve, fails: 0, timer })
      let sent = 0
      for (const r of this.relays.values()) if (this.sendTo(r.ws, ['EVENT', event])) sent++
      if (sent === 0) {
        // Not connected yet: try again as relays come up.
        const again = setInterval(() => {
          if (!this.pending.has(event.id)) return clearInterval(again)
          for (const r of this.relays.values()) if (this.sendTo(r.ws, ['EVENT', event])) sent++
          if (sent > 0) clearInterval(again)
        }, 1000)
      }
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
