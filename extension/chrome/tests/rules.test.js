// The rules the extension shares with the Rust crate (what it takes from relays and strangers),
// offline: no relay, no kick.com. The engine runs against stand-ins for chrome.storage, IndexedDB,
// WebSocket and the relay pool.
import { expect, test } from 'bun:test'
import { finalizeEvent, generateSecretKey, getEventHash, getPublicKey, nip44, nip59 } from 'nostr-tools'
import * as proto from '../src/proto.js'

// ---- stand-ins

globalThis.WebSocket = class {
  static OPEN = 1
  readyState = 0
  send() {}
  close() {}
}
const stored = {}
let failSave = false
globalThis.chrome = {
  storage: {
    local: {
      get: async (k) => ({ [k]: stored[k] }),
      set: async (o) => {
        if (failSave) throw new Error('QUOTA_BYTES quota exceeded')
        Object.assign(stored, o)
      },
    },
  },
}
const idbData = new Map()
const later = (f) => setTimeout(f, 0)
const db = {
  createObjectStore() {},
  transaction() {
    const t = {
      objectStore: () => ({
        get(k) {
          const r = {}
          later(() => ((r.result = idbData.get(k)), r.onsuccess?.()))
          return r
        },
        put(v, k) {
          idbData.set(k, v)
          later(() => t.oncomplete?.())
        },
      }),
    }
    return t
  },
}
globalThis.indexedDB = {
  open() {
    const req = { result: db }
    later(() => req.onsuccess?.())
    return req
  },
}

const { Engine, PROOF_FRESH } = await import('../src/engine.js')

const key = () => {
  const sk = generateSecretKey()
  return { sk, pk: getPublicKey(sk) }
}
const now = () => Math.floor(Date.now() / 1000)

function fakePool(events = []) {
  return {
    events,
    published: [],
    query: async () => events,
    async publish(ev) {
      this.published.push(ev)
      return true
    },
    subscribe() {},
    close() {},
  }
}

async function linkedEngine() {
  const changes = []
  const e = new Engine((w) => changes.push(w))
  await e.ready
  e.pool.close()
  const me = key()
  const phone = key()
  e.state.linked = { identity: me.pk, kickId: 1, kickName: 'me_here', by: phone.pk, at: 1 }
  e.state.myDevices = [phone.pk, e.devicePk]
  e.pool = fakePool()
  // What the worker reads from kick.com: the own bio carries the code.
  expect(e.checkOwnBio('bio ' + e.myKickCode())).toBe(true)
  return { e, me, changes }
}

/** Their Kick bio read just now, with their code in it. */
const provenNow = () => ({ kickVerified: true, kickVerifiedAt: Date.now() })

/** Someone: an identity, a device and their signed directory. */
function person(kickId, kickName, at = now()) {
  const id = key()
  const dev = key()
  const dir = (name = kickName, kid = kickId, t = at) =>
    finalizeEvent(
      {
        kind: proto.KIND_DIRECTORY,
        created_at: t,
        content: JSON.stringify({ v: 1, app: 'kciktv', kick_id: kid, kick_name: name, devices: [{ pk: dev.pk, name: 'phone', added: 1 }] }),
        tags: [['d', proto.DIRECTORY_D], ['i', `kick:${kid}`], ['t', 'kciktv']],
      },
      id.sk,
    )
  return { id, dev, dir }
}

/** A gift wrap dated `at` (wrapRumor picks its own time). */
function wrapAt(sender, rumor, to, at) {
  rumor = { ...rumor, id: getEventHash(rumor) }
  const seal = nip59.createSeal(rumor, sender.sk, to)
  const k = generateSecretKey()
  const content = nip44.encrypt(JSON.stringify(seal), nip44.getConversationKey(k, to))
  return finalizeEvent({ kind: proto.KIND_WRAP, created_at: at, content, tags: [['p', to]] }, k)
}
// ---- proto

test('directories: Kick name, id, ML-KEM key and time are checked (F3)', () => {
  const p = person(42, 'ali_42')
  expect(proto.parseDirectory(p.dir())).not.toBeNull()
  expect(proto.parseDirectory(p.dir(5))).toBeNull()
  expect(proto.parseDirectory(p.dir('Eddie\u202e'))).toBeNull()
  expect(proto.parseDirectory(p.dir('Verified ✓'))).toBeNull()
  expect(proto.parseDirectory(p.dir('a'))).toBeNull()
  expect(proto.parseDirectory(p.dir('a'.repeat(26)))).toBeNull()
  expect(proto.parseDirectory(p.dir('ali', 1.5))).toBeNull()
  expect(proto.parseDirectory(p.dir('ali', 0))).toBeNull()
  expect(proto.parseDirectory(p.dir('ali', 2 ** 53))).toBeNull()
  expect(proto.parseDirectory(p.dir('ali', 42, now() + 1000))).toBeNull()
  expect(proto.parseDirectory(p.dir('ali', 42, now() + 800))).not.toBeNull()
  const kem = (k) =>
    finalizeEvent(
      {
        kind: proto.KIND_DIRECTORY,
        created_at: now(),
        content: JSON.stringify({ v: 1, app: 'kciktv', kick_id: 42, kick_name: 'ali', devices: [{ pk: p.dev.pk, name: 'p', added: 1, kem: k }] }),
        tags: [['d', proto.DIRECTORY_D], ['i', 'kick:42']],
      },
      p.id.sk,
    )
  expect(proto.parseDirectory(kem('A'.repeat(1600)))).not.toBeNull()
  expect(proto.parseDirectory(kem('A'.repeat(1601)))).toBeNull()
  expect(proto.parseDirectory(kem(7))).toBeNull()
})

test('push endpoints: public https host names only (F7)', () => {
  for (const u of ['https://ntfy.sh/up123', 'https://push.example.com:8443/x?y=1', 'https://ntfy.example/upXYZ']) expect(proto.pushUrlOk(u)).toBe(true)
  for (const u of [
    'http://ntfy.sh/x',
    'https://10.0.0.1/x',
    'https://127.1/x',
    'https://0x7f000001/x',
    'https://[::1]/x',
    'https://localhost/x',
    'https://router/x',
    'https://nas.local/x',
    'https://pi.lan/x',
    'https://svc.internal/x',
    'https://box.home.arpa/x',
    'https://user@ntfy.sh/x',
    'https://ntfy.sh:x/y',
    'https://ntfy.sh/a b',
  ])
    expect(proto.pushUrlOk(u)).toBe(false)
})

test('messages longer than 8000 characters are dropped (F8)', () => {
  const dev = key()
  const r = (text) => ({ kind: proto.KIND_DM, created_at: now(), content: text, tags: [['p', 'a'.repeat(64)], [proto.FROM_TAG, 'b'.repeat(64)]], pubkey: dev.pk })
  expect(proto.readMessage(r('ç'.repeat(8000)))).not.toBeNull()
  expect(proto.readMessage(r('x'.repeat(8001)))).toBeNull()
  expect(proto.readMessage({ ...r('hi'), tags: 'nope' })).toBeNull()
})

test('wraps carry their full lifetime past the tweaked time', () => {
  const [a, b] = [key(), key()]
  const out = proto.sealMessage(a.sk, a.pk, b.pk, 'x', null, [b.pk])
  const ev = out.wraps[0].event
  const exp = Number(ev.tags.find((t) => t[0] === 'expiration')[1])
  expect(exp - ev.created_at).toBe(proto.EXPIRE_MESSAGE + 2 * 86400)
})

// ---- engine

test('a new Kick name drops the Kick proof (F1)', async () => {
  const { e } = await linkedEngine()
  const p = person(500, 'streamer_a')
  e.applyDirectory(proto.parseDirectory(p.dir('streamer_a', 500, now() - 100)), false, true)
  const c = e.state.contacts[p.id.pk]
  c.kickVerified = true
  c.kickVerifiedAt = Date.now()
  // Only the case changed: still the same account.
  e.applyDirectory(proto.parseDirectory(p.dir('Streamer_A', 500, now() - 50)), false, false)
  expect(c.kickVerified).toBe(true)
  e.applyDirectory(proto.parseDirectory(p.dir('Eddie', 500, now() - 10)), false, false)
  expect(c.kickVerified).toBe(false)
  expect(c.kickVerifiedAt).toBeUndefined()
  expect(c.keyChanged).toBe(true)
  expect(c.kickName).toBe('Eddie')
})

test('someone writing first neither pins the Kick account nor is kept (F2, F8)', async () => {
  const { e, me } = await linkedEngine()
  const s = person(900, 'famous')
  e.pool = fakePool([s.dir()])
  const out = proto.sealMessage(s.dev.sk, s.id.pk, me.pk, 'hello', null, [e.devicePk])
  await e.onWrap(out.wraps[0].event)
  expect(e.state.pins[900]).toBeUndefined()
  expect(e.state.contacts[s.id.pk]).toBeUndefined()
  expect(e.strangers.has(s.id.pk)).toBe(true)
  expect(e.state.requests[s.id.pk].map((m) => m.text)).toEqual(['hello'])
  // Not proven yet: held out of sight (not even a request) until their bio is read.
  expect(e.requests()).toEqual([])
  expect(e.checkBio(s.id.pk, 'just a streamer')).toBe(false)
  expect(e.requests()).toEqual([])
  expect(e.checkBio(s.id.pk, 'hi ' + proto.bioCode(s.id.pk, 900))).toBe(true)
  expect(e.requests()[0].contact.kickName).toBe('famous')
  // Proven by the bio: trusted for the account, still not kept.
  expect(e.state.pins[900]).toBe(s.id.pk)
  expect(e.state.contacts[s.id.pk]).toBeUndefined()
  // Accepting is the user's doing: kept now.
  await e.acceptRequest(s.id.pk)
  expect(e.state.contacts[s.id.pk].accepted).toBe(true)
  expect(e.state.pins[900]).toBe(s.id.pk)
  expect(e.state.conversations[s.id.pk].map((m) => m.text)).toEqual(['hello'])
})

test('"nobody new": a stranger is dropped without a lookup, nothing kept (F2)', async () => {
  const { e, me } = await linkedEngine()
  e.state.writePolicy = 'nobody'
  const s = person(901, 'someone')
  let asked = 0
  e.pool = fakePool([s.dir()])
  const q = e.pool.query
  e.pool.query = async (f) => (asked++, q(f))
  await e.onWrap(proto.sealMessage(s.dev.sk, s.id.pk, me.pk, 'x', null, [e.devicePk]).wraps[0].event)
  expect(asked).toBe(0)
  expect(e.state.pins[901]).toBeUndefined()
  expect(e.strangers.size + Object.keys(e.state.contacts).length + Object.keys(e.state.requests).length).toBe(0)
})

test('a Kick account is only the identity whose code is in its bio (F2)', async () => {
  const { e } = await linkedEngine()
  const [a, b] = [person(77, 'claimed'), person(77, 'claimed')]
  e.pool = fakePool([a.dir(), b.dir()])
  expect(await e.findKickUser(77, '')).toEqual({ unproven: true })
  expect(e.state.pins[77]).toBeUndefined()
  // The bio decides.
  const r = await e.findKickUser(77, 'hi ' + proto.bioCode(b.id.pk, 77))
  expect(r.identity).toBe(b.id.pk)
  expect(r.kickVerified).toBe(true)
  expect(e.state.pins[77]).toBe(b.id.pk)
  // Pinned, but the code gone from the bio: no one.
  expect(await e.findKickUser(77, 'hi')).toEqual({ unproven: true })
  // One claim alone, no code: no one either.
  const c = person(78, 'single')
  e.pool = fakePool([c.dir()])
  expect(await e.findKickUser(78, '')).toEqual({ unproven: true })
  expect(e.state.pins[78]).toBeUndefined()
  // Nobody claims it.
  e.pool = fakePool([])
  expect(await e.findKickUser(79, '')).toBeNull()
})

test('a forged copy is not "seen"; the inbox only moves for wraps that opened, never far ahead (F4)', async () => {
  const { e, me } = await linkedEngine()
  const s = person(902, 'friend')
  e.state.contacts[s.id.pk] = { kickId: 902, kickName: 'friend', devices: [s.dev.pk], directoryAt: 1, verified: false, keyChanged: false, accepted: true, ...provenNow() }
  // As a relay hands them over (parsed JSON: no "already verified" mark from nostr-tools).
  const real = JSON.parse(JSON.stringify(proto.sealMessage(s.dev.sk, s.id.pk, me.pk, 'real', null, [e.devicePk]).wraps[0].event))
  const forged = { ...real, content: 'junk', sig: real.sig.replace(/^./, (c) => (c === '0' ? '1' : '0')) }
  await e.onWrap(forged)
  expect(e.state.seen).not.toContain(real.id)
  await e.onWrap(real)
  expect(e.state.conversations[s.id.pk].map((m) => m.text)).toEqual(['real'])
  // Signed, far ahead, but not for us: the inbox doesn't move.
  const before = e.state.inboxSince
  const junk = finalizeEvent({ kind: proto.KIND_WRAP, created_at: now() + 86400 * 365, content: 'x', tags: [['p', e.devicePk]] }, generateSecretKey())
  await e.onWrap(junk)
  expect(e.state.inboxSince).toBe(before)
  // Opened, far ahead: capped.
  const rumor = { kind: proto.KIND_DM, created_at: now(), content: 'later', tags: [['p', me.pk], [proto.FROM_TAG, s.id.pk]], pubkey: s.dev.pk }
  await e.onWrap(wrapAt(s.dev, rumor, e.devicePk, now() + 86400 * 365))
  expect(e.state.inboxSince).toBeLessThanOrEqual(now() + proto.MAX_SKEW)
  expect(e.state.inboxSince).toBeGreaterThan(now())
})

test('message times are capped, and deleted messages stay deleted (F9)', async () => {
  const { e, me } = await linkedEngine()
  const s = person(903, 'pal')
  e.state.contacts[s.id.pk] = { kickId: 903, kickName: 'pal', devices: [s.dev.pk], directoryAt: 1, verified: false, keyChanged: false, accepted: true, ...provenNow() }
  const rumor = { kind: proto.KIND_DM, created_at: now() + 86400, content: 'from the future', tags: [['p', me.pk], [proto.FROM_TAG, s.id.pk]], pubkey: s.dev.pk }
  const w1 = wrapAt(s.dev, rumor, e.devicePk, now())
  await e.onWrap(w1)
  const m = e.state.conversations[s.id.pk][0]
  expect(m.at).toBeLessThanOrEqual(now() + 300)
  e.deleteMessage(s.id.pk, m.id)
  // The same message again (another wrap of it, or one the seen list forgot).
  await e.onWrap(wrapAt(s.dev, rumor, e.devicePk, now()))
  expect(e.state.conversations[s.id.pk]).toEqual([])
})

test('an older control from a device is dropped; push URLs only from those who may write (F7, F9)', async () => {
  const { e, me } = await linkedEngine()
  const s = person(904, 'buddy')
  e.state.contacts[s.id.pk] = { kickId: 904, kickName: 'buddy', devices: [s.dev.pk], directoryAt: 1, verified: false, keyChanged: false, ...provenNow() }
  const push = (url, at) => {
    const rumor = { kind: proto.KIND_CONTROL, created_at: at, content: JSON.stringify({ t: 'push', url }), tags: [['p', me.pk], [proto.FROM_TAG, s.id.pk]], pubkey: s.dev.pk }
    return wrapAt(s.dev, rumor, e.devicePk, now())
  }
  // Not someone I let in yet: not kept.
  await e.onWrap(push('https://ntfy.sh/a', now() - 10))
  expect(e.state.contacts[s.id.pk].push?.[s.dev.pk]).toBeUndefined()
  e.state.contacts[s.id.pk].accepted = true
  await e.onWrap(push('https://ntfy.sh/b', now() - 5))
  expect(e.state.contacts[s.id.pk].push[s.dev.pk]).toBe('https://ntfy.sh/b')
  // Replayed older one: dropped.
  await e.onWrap(push('https://ntfy.sh/old', now() - 100))
  expect(e.state.contacts[s.id.pk].push[s.dev.pk]).toBe('https://ntfy.sh/b')
  // A host inside the network: not taken (and the old one goes, as for "none").
  await e.onWrap(push('https://192.168.1.1/x', now()))
  expect(e.state.contacts[s.id.pk].push[s.dev.pk]).toBeUndefined()
})

test('wrong message keys: 20 an hour from everyone together, 10 answers (F12)', async () => {
  const { e } = await linkedEngine()
  e.state.writeKey = '1234'
  const strangers = []
  for (let i = 0; i < 25; i++) {
    const s = person(1000 + i, 'guess_' + i)
    e.rememberStranger(s.id.pk, { kickId: 1000 + i, kickName: 'guess_' + i, devices: [s.dev.pk], directoryAt: 1, verified: false, keyChanged: false })
    strangers.push(s)
  }
  const msg = (i, k) => ({ id: (i.toString(16) + k).padStart(64, '0'), text: 'x', createdAt: now(), key: k })
  // One wrong try each from 25 identities.
  for (let i = 0; i < 25; i++) e.deliver(strangers[i].id.pk, msg(i, '0000'), false)
  expect(e.state.keyFailures.length).toBe(20)
  expect(e.pool.published.length).toBe(10)
  // Past the limit even the right key isn't tried.
  e.deliver(strangers[24].id.pk, msg(99, '1234'), false)
  expect(e.state.requests[strangers[24].id.pk]).toBeUndefined()
  // An hour later it is.
  e.state.keyFailures = []
  e.deliver(strangers[23].id.pk, msg(98, '1234'), false)
  expect(e.state.requests[strangers[23].id.pk].length).toBe(1)
})

test('held requests: text per person is bounded (F8)', async () => {
  const { e } = await linkedEngine()
  const s = person(905, 'chatty')
  e.rememberStranger(s.id.pk, { kickId: 905, kickName: 'chatty', devices: [s.dev.pk], directoryAt: 1, verified: false, keyChanged: false })
  for (let i = 0; i < 20; i++) e.deliver(s.id.pk, { id: i.toString(16).padStart(64, '0'), text: 'y'.repeat(8000), createdAt: now() + i }, false)
  const held = e.state.requests[s.id.pk]
  expect(held.reduce((a, m) => a + m.text.length, 0)).toBeLessThanOrEqual(16000)
  expect(held.at(-1).id).toBe((19).toString(16).padStart(64, '0'))
})

test('a failed save is shown, not swallowed (F8)', async () => {
  const { e, changes } = await linkedEngine()
  failSave = true
  await e.save(true)
  failSave = false
  expect(e.saveError).toContain('quota')
  expect(e.snapshot().saveError).toContain('quota')
  expect(changes).toContain('saveError')
  await e.save(true)
  expect(e.saveError).toBeNull()
})

// ---- Kick bio proofs: only proven accounts talk, and the code has to stay in the bio

/** A contact I wrote to, proven by their bio just now. */
function friend(e, kickId, kickName) {
  const s = person(kickId, kickName)
  e.state.contacts[s.id.pk] = { kickId, kickName, devices: [s.dev.pk], directoryAt: 1, verified: false, keyChanged: false, accepted: true, ...provenNow() }
  return s
}
const from = (e, me, s, text) => e.onWrap(proto.sealMessage(s.dev.sk, s.id.pk, me.pk, text, null, [e.devicePk]).wraps[0].event)
const texts = (e, s) => (e.state.conversations[s.id.pk] || []).map((m) => m.text)

test('proofs must stay in the bio', async () => {
  const { e, me } = await linkedEngine()
  const berk = friend(e, 950, 'berk')
  await from(e, me, berk, 'selam')
  expect(texts(e, berk)).toEqual(['selam'])

  // Berk's proof wasn't read in a day: what he writes waits (not a request: he is a contact).
  e.state.contacts[berk.id.pk].kickVerifiedAt = Date.now() - PROOF_FRESH - 1000
  await from(e, me, berk, 'orda mısın')
  expect(texts(e, berk)).toEqual(['selam'])
  expect(e.requests()).toEqual([])
  // Read again, still there: it comes in.
  expect(e.checkBio(berk.id.pk, proto.bioCode(berk.id.pk, 950))).toBe(true)
  expect(texts(e, berk)).toEqual(['selam', 'orda mısın'])

  // My own code taken out: nothing goes out, nothing comes in, until it is back.
  expect(e.checkOwnBio('no code')).toBe(false)
  expect(e.snapshot().ownProven).toBe(false)
  await expect(e.send(berk.id.pk, 'x')).rejects.toThrow('not proven')
  expect(e.sendBlock(berk.id.pk)).toBe('not proven')
  await from(e, me, berk, 'hala burda')
  expect(texts(e, berk)).toEqual(['selam', 'orda mısın'])
  expect(e.checkOwnBio('bio ' + e.myKickCode())).toBe(true)
  expect(texts(e, berk)).toEqual(['selam', 'orda mısın', 'hala burda'])

  // Their code taken out: unproven again, nothing goes to them until it is back.
  expect(e.checkBio(berk.id.pk, 'just berk')).toBe(false)
  expect(e.contact(berk.id.pk).kickVerified).toBe(false)
  expect(e.sendBlock(berk.id.pk)).toBe('peer not proven')
  await expect(e.send(berk.id.pk, 'x')).rejects.toThrow('peer not proven')
  await from(e, me, berk, 'kod gitti')
  expect(texts(e, berk)).toEqual(['selam', 'orda mısın', 'hala burda'])
  expect(e.requests()).toEqual([])
  expect(e.checkBio(berk.id.pk, proto.bioCode(berk.id.pk, 950))).toBe(true)
  expect(texts(e, berk)).toEqual(['selam', 'orda mısın', 'hala burda', 'kod gitti'])
  expect((await e.send(berk.id.pk, 'tamam')).status).toBe('sent')
})

test('unproven, nothing is sent or let in', async () => {
  const { e, me } = await linkedEngine()
  const ali = friend(e, 951, 'ali')
  e.state.ownProvenAt = 0
  // Never read: a contact's message waits, nothing goes.
  await from(e, me, ali, 'selam')
  expect(texts(e, ali)).toEqual([])
  await expect(e.send(ali.id.pk, 'selam')).rejects.toThrow('not proven')
  expect(e.pool.published).toEqual([])
  expect(e.checkOwnBio('just a streamer')).toBe(false)
  expect(texts(e, ali)).toEqual([])
  expect(e.checkOwnBio('just a streamer ' + e.myKickCode().toUpperCase())).toBe(true)
  expect(texts(e, ali)).toEqual(['selam'])
})

test('"nobody new" keeps what contacts wrote while their proof is read again', async () => {
  const { e, me } = await linkedEngine()
  const ali = friend(e, 952, 'ali')
  e.state.contacts[ali.id.pk].kickVerifiedAt = Date.now() - PROOF_FRESH - 1000
  const s = person(953, 'stranger')
  e.rememberStranger(s.id.pk, { kickId: 953, kickName: 'stranger', devices: [s.dev.pk], directoryAt: 1, verified: false, keyChanged: false })
  e.deliver(s.id.pk, { id: 'a'.repeat(64), text: 'hi', createdAt: now() }, false)
  await from(e, me, ali, 'bekle')
  expect(Object.keys(e.state.requests).sort()).toEqual([ali.id.pk, s.id.pk].sort())
  e.setSettings({ policy: 'nobody' })
  expect(Object.keys(e.state.requests)).toEqual([ali.id.pk])
  // A contact still waits under "nobody new" (a stranger is dropped).
  await from(e, me, ali, 'hala')
  expect(e.state.requests[ali.id.pk].map((m) => m.text)).toEqual(['bekle', 'hala'])
  expect(e.checkBio(ali.id.pk, proto.bioCode(ali.id.pk, 952))).toBe(true)
  expect(texts(e, ali)).toEqual(['bekle', 'hala'])
})

test('a stranger proven by the bio is a request, told once', async () => {
  const { e, me, changes } = await linkedEngine()
  const s = person(954, 'cem')
  e.pool = fakePool([s.dir()])
  await from(e, me, s, 'merhaba')
  await from(e, me, s, 'naber')
  expect(e.requests()).toEqual([])
  expect(changes.filter((w) => w && w.type === 'request' && w.proven)).toEqual([])
  expect(e.checkBio(s.id.pk, proto.bioCode(s.id.pk, 954))).toBe(true)
  expect(e.checkBio(s.id.pk, proto.bioCode(s.id.pk, 954))).toBe(true)
  expect(changes.filter((w) => w && w.type === 'request' && w.proven)).toEqual([{ type: 'request', peer: s.id.pk, proven: true }])
  expect(e.requests()[0].messages.map((m) => m.text)).toEqual(['merhaba', 'naber'])
  // Someone else claiming Cem's account: held as a stranger too, the pin stays Cem's.
  const fake = person(954, 'cem')
  e.pool = fakePool([fake.dir()])
  await from(e, me, fake, 'ben cem')
  expect(e.state.pins[954]).toBe(s.id.pk)
  expect(e.requests().length).toBe(1)
})

test('another Kick account must prove itself again', async () => {
  const { e } = await linkedEngine()
  e.state.linked = null
  e.createIdentity({ id: 1, name: 'me_here' })
  e.state.ownProvenAt = Date.now()
  e.createIdentity({ id: 1, name: 'me_here' })
  expect(e.ownProven()).toBe(true)
  e.createIdentity({ id: 2, name: 'someone_else' })
  expect(e.ownProven()).toBe(false)
})

// ---- relays

test('the relay list: checked, unchanged is no change, back to the defaults; the directory names the public ones', async () => {
  const { e } = await linkedEngine()
  const { DEFAULT_RELAYS } = await import('../src/engine.js')
  // Restarted on a stand-in pool; one-off publishes recorded.
  e.start = function () {
    if (!this.pool) this.pool = fakePool()
  }
  const once = []
  e.publishOnce = async (url, evs) => (once.push([url, evs.map((x) => x.id)]), [])
  e.state.linked = null
  e.createIdentity({ id: 1, name: 'me_here' })
  once.length = 0
  expect(e.state.relays).toEqual(DEFAULT_RELAYS)
  // Junk only: nothing changes.
  expect(e.setRelays(['https://x.org', ' '])).toBe(false)
  expect(e.setRelays(['wss://relay.mine.org/', 'wss://relay.mine.org', 'ws://127.0.0.1:7000'])).toBe(true)
  expect(e.state.relays).toEqual(['wss://relay.mine.org', 'ws://127.0.0.1:7000'])
  expect(e.state.directoryPublished).toBe(0)
  expect(e.setRelays(['wss://relay.mine.org', 'ws://127.0.0.1:7000'])).toBe(false)
  // Signed again (due): only the public relay in it, and the defaults left out get it too.
  e.publishDirectory(false)
  const dir = e.pool.published.at(-1)
  expect(proto.parseDirectory(dir).directory.relays).toEqual(['wss://relay.mine.org'])
  expect(once).toEqual(DEFAULT_RELAYS.map((u) => [u, [dir.id]]))
  // Not due (only changed): the pool's relays only.
  once.length = 0
  e.publishDirectory(true)
  expect(once).toEqual([])
  // Not running: the list, all down.
  e.stop()
  expect(e.relayStatus()).toEqual([
    { url: 'wss://relay.mine.org', up: false, backup: false },
    { url: 'ws://127.0.0.1:7000', up: false, backup: false },
  ])
  expect(e.resetRelays()).toBe(true)
  expect(e.state.relays).toEqual(DEFAULT_RELAYS)
  expect(e.resetRelays()).toBe(false)
  // At most twelve.
  expect(e.setRelays(Array.from({ length: 20 }, (_, i) => `wss://r${i}.example.org`))).toBe(true)
  expect(e.state.relays.length).toBe(12)
})

test("a contact's relays come from their directory; their wraps go there too and count as sent", async () => {
  const { e } = await linkedEngine()
  const berk = friend(e, 960, 'berk')
  const relays = ['wss://nos.lol', 'wss://berk.example.org', 'wss://localhost', 'wss://b2.example.org', 'wss://b3.example.org', 'wss://b4.example.org', 'wss://b5.example.org']
  const content = JSON.stringify({ v: 1, app: 'kciktv', kick_id: 960, kick_name: 'berk', devices: [{ pk: berk.dev.pk, name: 'phone', added: 1 }], relays })
  const ev = finalizeEvent({ kind: proto.KIND_DIRECTORY, created_at: now(), content, tags: [['d', proto.DIRECTORY_D], ['i', 'kick:960'], ['t', 'kciktv']] }, berk.id.sk)
  e.applyDirectory(proto.parseDirectory(ev), false, false)
  const c = e.state.contacts[berk.id.pk]
  expect(c.relays).toEqual(['wss://nos.lol', 'wss://berk.example.org', 'wss://b2.example.org', 'wss://b3.example.org', 'wss://b4.example.org', 'wss://b5.example.org'])
  // No relay of mine takes it; one of theirs does.
  e.pool.publish = async () => false
  const once = []
  e.publishOnce = async (url, evs) => {
    once.push([url, evs])
    return url === 'wss://berk.example.org' ? evs.map((x) => x.id) : []
  }
  const m = await e.send(berk.id.pk, 'selam')
  // Not the relays I have (nos.lol), at most four, and only the wraps for Berk's devices.
  expect(once.map((x) => x[0])).toEqual(['wss://berk.example.org', 'wss://b2.example.org', 'wss://b3.example.org', 'wss://b4.example.org'])
  for (const [, evs] of once) expect(evs.map((x) => x.tags.find((t) => t[0] === 'p')[1])).toEqual([berk.dev.pk])
  expect(e.state.conversations[berk.id.pk].find((x) => x.id === m.id).status).toBe('sent')
  // Nowhere: failed.
  e.publishOnce = async () => []
  const m2 = await e.send(berk.id.pk, 'naber')
  expect(e.state.conversations[berk.id.pk].find((x) => x.id === m2.id).status).toBe('failed')
  // Receipts to them go there too.
  once.length = 0
  e.publishOnce = async (url, evs) => (once.push([url, evs]), [])
  e.sendReceipt(berk.id.pk, false, ['a'.repeat(64)], true)
  expect(once.length).toBe(4)
})
