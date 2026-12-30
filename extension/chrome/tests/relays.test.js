// Relay addresses, the directory's relay list, the backup watchdog and one-off publishes, as
// kciktv-messenger checks and does them (proto.rs `relay_urls`, `directory_relays`; relay.rs).
import { afterEach, expect, test } from 'bun:test'
import { finalizeEvent, generateSecretKey, getPublicKey } from 'nostr-tools'
import * as proto from '../src/proto.js'
import { BACKUP_AFTER, BACKUP_RELAYS, BACKUP_UNTIL, Pool, publishOnce, watchStep } from '../src/relay.js'
import { cleanOwnRelays, MAX_RELAYS, relayToAdd } from '../src/relayurl.js'

const key = () => {
  const sk = generateSecretKey()
  return { sk, pk: getPublicKey(sk) }
}
const now = () => Math.floor(Date.now() / 1000)

// ---- a WebSocket stand-in the tests drive

const sockets = []
class FakeWS {
  static OPEN = 1
  constructor(url) {
    this.url = url
    this.readyState = 0
    this.sent = []
    sockets.push(this)
  }
  send(m) {
    this.sent.push(JSON.parse(m))
  }
  close() {
    if (this.readyState === 3) return
    this.readyState = 3
    this.onclose?.()
  }
  open() {
    this.readyState = 1
    this.onopen?.()
  }
  answer(msg) {
    this.onmessage?.({ data: JSON.stringify(msg) })
  }
}
const realWS = globalThis.WebSocket
const useFake = () => {
  sockets.length = 0
  globalThis.WebSocket = FakeWS
}
afterEach(() => {
  globalThis.WebSocket = realWS
})

// ---- addresses

test('relay addresses: public wss:// host names only (relay_urls)', () => {
  expect(proto.relayUrlOk('wss://nos.lol', false)).toBe(true)
  expect(proto.relayUrlOk('wss://relay.example.com:7447/path', false)).toBe(true)
  for (const bad of [
    'ws://nos.lol',
    'https://nos.lol',
    'wss://localhost',
    'wss://127.0.0.1',
    'wss://192.168.0.10:8080',
    'wss://[::1]',
    'wss://router.lan',
    'wss://printer.local',
    'wss://x.localhost',
    'wss://user@10.0.0.1',
    'wss://',
    'wss://no dot',
    'wss://0x7f.1',
    'wss://10.0.0.1.',
  ])
    expect([bad, proto.relayUrlOk(bad, false)]).toEqual([bad, false])
  expect(proto.relayUrlOk('ws://127.0.0.1:7000', true)).toBe(true)
  expect(proto.relayUrlOk('http://x.y', true)).toBe(false)
  // Also: not too long, no control characters, ASCII host names only.
  expect(proto.relayUrlOk('wss://' + 'a'.repeat(191) + '.org', false)).toBe(false)
  expect(proto.relayUrlOk('wss://nos.lol\u0000', false)).toBe(false)
  expect(proto.relayUrlOk('wss://relay.\u212Aick.com', false)).toBe(false)
  expect(proto.relayUrlOk('wss://NOS.LOL.', false)).toBe(true)
  expect(proto.relayUrlOk('ws://', true)).toBe(false)
})

/** A signed directory whose content is `extra` over the usual fields. */
function dirWith(id, dev, extra) {
  const content = JSON.stringify({ v: 1, app: 'kciktv', kick_id: 5, kick_name: 'ok', devices: [{ pk: dev.pk, name: 'p', added: 1 }], ...extra })
  return finalizeEvent({ kind: proto.KIND_DIRECTORY, created_at: now(), content, tags: [['d', proto.DIRECTORY_D], ['i', 'kick:5'], ['t', 'kciktv']] }, id.sk)
}

test('directories name public relays only, at most 8 (directory_relays)', () => {
  const [id, dev] = [key(), key()]
  // Without relays: the field is left out (old clients read it as before).
  const plain = proto.directoryEvent(id.sk, { kick_id: 5, kick_name: 'ok', devices: [{ pk: dev.pk, name: 'p', added: 1 }] })
  expect(plain.content.includes('relays')).toBe(false)
  expect(proto.parseDirectory(plain).directory.relays).toEqual([])
  const p = proto.parseDirectory(dirWith(id, dev, { relays: ['wss://nos.lol/', 'wss://nos.lol', 'wss://192.168.1.1', 'ws://a.b', 'wss://relay.x.org'] }))
  expect(p.directory.relays).toEqual(['wss://nos.lol', 'wss://relay.x.org'])
  const many = (n) => Array.from({ length: n }, (_, i) => `wss://r${i}.example.org`)
  expect(proto.parseDirectory(dirWith(id, dev, { relays: many(20) })).directory.relays.length).toBe(proto.MAX_DIRECTORY_RELAYS)
  expect(proto.parseDirectory(dirWith(id, dev, { relays: many(32) }))).not.toBeNull()
  expect(proto.parseDirectory(dirWith(id, dev, { relays: many(40) }))).toBeNull()
  // Not a list of strings: refused, as serde refuses it.
  expect(proto.parseDirectory(dirWith(id, dev, { relays: 'wss://nos.lol' }))).toBeNull()
  expect(proto.parseDirectory(dirWith(id, dev, { relays: [1] }))).toBeNull()
  expect(proto.parseDirectory(dirWith(id, dev, { relays: null }))).toBeNull()
  // Signed here: only the public ones go in.
  const with_ = proto.directoryEvent(id.sk, { kick_id: 5, kick_name: 'ok', devices: [{ pk: dev.pk, name: 'p', added: 1 }], relays: ['wss://nos.lol', 'wss://localhost'] })
  expect(JSON.parse(with_.content).relays).toEqual(['wss://nos.lol'])
  expect(proto.parseDirectory(with_).directory.relays).toEqual(['wss://nos.lol'])
  // Case and trailing slashes don't make another relay.
  expect(proto.cleanRelays(['wss://Nos.Lol/', 'wss://nos.lol', ' wss://relay.x.org '])).toEqual(['wss://Nos.Lol', 'wss://relay.x.org'])
})

test('the own list: ws:// allowed, no repeats, at most 12; what "Add" takes', () => {
  expect(cleanOwnRelays(['wss://relay.mine.org/', 'wss://relay.mine.org', 'ws://127.0.0.1:7000', 'https://x.org', ' '])).toEqual(['wss://relay.mine.org', 'ws://127.0.0.1:7000'])
  expect(cleanOwnRelays(Array.from({ length: 20 }, (_, i) => `wss://r${i}.example.org`)).length).toBe(MAX_RELAYS)
  const list = ['wss://nos.lol']
  expect(relayToAdd('  ', list)).toBeNull()
  expect(relayToAdd('relay.x.org/', list)).toEqual({ url: 'wss://relay.x.org' })
  expect(relayToAdd('ws://192.168.1.5:7000', list)).toEqual({ url: 'ws://192.168.1.5:7000' })
  expect(relayToAdd('https://relay.x.org', list)).toEqual({ error: 'bad' })
  expect(relayToAdd('NOS.lol', list)).toEqual({ error: 'have' })
  const full = Array.from({ length: MAX_RELAYS }, (_, i) => `wss://r${i}.example.org`)
  expect(relayToAdd('relay.x.org', full)).toEqual({ error: 'full' })
})

// ---- the backup watchdog

test('backups join after 120 s mostly down and leave after 600 s fine', () => {
  const w = { lowSince: null, fineSince: null }
  const look = (t, ownUp, on, own = 4) => watchStep(w, { now: t, own, ownUp, on })
  expect(look(0, 1, false)).toBeNull()
  expect(look(BACKUP_AFTER - 1, 1, false)).toBeNull()
  expect(look(BACKUP_AFTER, 1, false)).toBe(true)
  expect(look(BACKUP_AFTER + 15, 0, true)).toBeNull()
  // Fine again (two up): they stay until it lasted.
  expect(look(200, 2, true)).toBeNull()
  expect(look(200 + BACKUP_UNTIL - 1, 3, true)).toBeNull()
  expect(look(200 + BACKUP_UNTIL, 3, true)).toBe(false)
  // A dip starts the count again.
  const v = { lowSince: null, fineSince: null }
  expect(watchStep(v, { now: 0, own: 4, ownUp: 0, on: false })).toBeNull()
  expect(watchStep(v, { now: 60, own: 4, ownUp: 4, on: false })).toBeNull()
  expect(watchStep(v, { now: 70, own: 4, ownUp: 1, on: false })).toBeNull()
  expect(watchStep(v, { now: 189, own: 4, ownUp: 1, on: false })).toBeNull()
  expect(watchStep(v, { now: 190, own: 4, ownUp: 1, on: false })).toBe(true)
  // One relay of one's own: that one has to be up.
  const one = { lowSince: null, fineSince: null }
  expect(watchStep(one, { now: 0, own: 1, ownUp: 1, on: false })).toBeNull()
  expect(watchStep(one, { now: 10, own: 1, ownUp: 0, on: false })).toBeNull()
  expect(watchStep(one, { now: 130, own: 1, ownUp: 0, on: false })).toBe(true)
})

test('the pool: backups wait, join when the watchdog says, and leave again', () => {
  useFake()
  const seen = []
  const pool = new Pool(['wss://a.example.org', 'wss://b.example.org'], { onStatus: (up, total) => seen.push([up, total]), backups: ['wss://a.example.org/', ...BACKUP_RELAYS] })
  expect(pool.urls.length).toBe(2 + BACKUP_RELAYS.length)
  expect(sockets.map((s) => s.url)).toEqual(['wss://a.example.org', 'wss://b.example.org'])
  expect(pool.relayStatus()).toEqual([
    { url: 'wss://a.example.org', up: false, backup: false },
    { url: 'wss://b.example.org', up: false, backup: false },
  ])
  pool.subscribe('inbox', [{ kinds: [1059] }])
  sockets[0].open()
  expect(seen.at(-1)).toEqual([1, 2])
  // One of two up: low; two minutes later the backups come.
  pool.watchTick(1000)
  pool.watchTick(1000 + BACKUP_AFTER - 1)
  expect(pool.backupsOn).toBe(false)
  pool.watchTick(1000 + BACKUP_AFTER)
  expect(pool.backupsOn).toBe(true)
  expect(pool.active).toBe(2 + BACKUP_RELAYS.length)
  expect(sockets.slice(2).map((s) => s.url)).toEqual(BACKUP_RELAYS)
  // A backup gets the subscriptions and what no relay took yet.
  pool.publish({ id: 'e1' }, 50).catch(() => {})
  sockets[2].open()
  expect(sockets[2].sent).toEqual([['REQ', 'inbox', { kinds: [1059] }], ['EVENT', { id: 'e1' }]])
  expect(pool.relayStatus().filter((r) => r.backup).length).toBe(BACKUP_RELAYS.length)
  expect(seen.at(-1)).toEqual([2, 2 + BACKUP_RELAYS.length])
  // Both own relays up for ten minutes: the backups go.
  sockets[1].open()
  pool.watchTick(2000)
  pool.watchTick(2000 + BACKUP_UNTIL)
  expect(pool.backupsOn).toBe(false)
  expect(sockets[2].readyState).toBe(3)
  expect(pool.relayStatus().length).toBe(2)
  expect(seen.at(-1)).toEqual([2, 2])
  pool.close()
})

test('one-off publishes: the ids a relay took (accepted or a duplicate)', async () => {
  useFake()
  const evs = [{ id: 'a' }, { id: 'b' }, { id: 'c' }]
  const p = publishOnce('wss://berk.example.org', evs, 1000)
  const ws = sockets[0]
  expect(ws.url).toBe('wss://berk.example.org')
  ws.open()
  expect(ws.sent).toEqual(evs.map((e) => ['EVENT', e]))
  ws.answer(['OK', 'a', true, ''])
  ws.answer(['OK', 'b', false, 'duplicate: have it'])
  ws.answer(['OK', 'x', true, ''])
  ws.answer(['OK', 'c', false, 'blocked: no'])
  expect(await p).toEqual(['a', 'b'])
  expect(ws.readyState).toBe(3)
  // No answer in time: what was taken by then.
  const q = publishOnce('wss://slow.example.org', [{ id: 'd' }], 20)
  sockets[1].open()
  expect(await q).toEqual([])
  // Never connected: nothing.
  const r = publishOnce('wss://down.example.org', [{ id: 'e' }], 20, 20)
  expect(await r).toEqual([])
})
