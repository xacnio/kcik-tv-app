// The extension's protocol against the Rust crate's (target/debug/examples/interop): what one
// side seals the other opens. Build the example first: cargo build -p kciktv-messenger --example interop
import { expect, test } from 'bun:test'
import { mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { generateSecretKey, getPublicKey } from 'nostr-tools'
import { bytesToHex } from '@noble/hashes/utils.js'
import * as proto from '../src/proto.js'

const exe = resolve(import.meta.dir, '../../../target/debug/examples/interop' + (process.platform === 'win32' ? '.exe' : ''))
const dir = mkdtempSync(join(tmpdir(), 'kcm-interop-'))
let n = 0
function rust(req) {
  const a = join(dir, `req${++n}.json`)
  const b = join(dir, `res${n}.json`)
  writeFileSync(a, JSON.stringify(req))
  const p = Bun.spawnSync([exe, a, b])
  if (p.exitCode !== 0) throw new Error(p.stderr.toString())
  return JSON.parse(readFileSync(b, 'utf8'))
}
const key = () => {
  const sk = generateSecretKey()
  return { sk, hex: bytesToHex(sk), pk: getPublicKey(sk) }
}

test('a message sealed here opens in Rust', () => {
  const [aliId, aliDev, berkId, berkDev] = [key(), key(), key(), key()]
  const out = proto.sealMessage(aliDev.sk, aliId.pk, berkId.pk, 'selam 👋', null, [berkDev.pk])
  const r = rust({ op: 'open', sk: berkDev.hex, wrap: out.wraps[0].event })
  expect(r.text).toBe('selam 👋')
  expect(r.id).toBe(out.id)
  expect(r.from).toBe(aliId.pk)
  expect(r.device).toBe(aliDev.pk)
  expect(r.to).toBe(berkId.pk)
})

test('a message sealed in Rust opens here', () => {
  const [aliId, aliDev, berkId, berkDev] = [key(), key(), key(), key()]
  const r = rust({ op: 'seal', sk: berkDev.hex, me: berkId.pk, peer: aliId.pk, text: 'naber', to: aliDev.pk })
  const { rumor, senderDevice } = proto.openWrap(aliDev.sk, r.wrap)
  const m = proto.readMessage(rumor)
  expect(senderDevice).toBe(berkDev.pk)
  expect(m.text).toBe('naber')
  expect(m.id).toBe(r.id)
  expect(m.senderIdentity).toBe(berkId.pk)
  expect(m.to).toBe(aliId.pk)
})

test('the phone (Rust) links this device', () => {
  const [me, phone, ext, berk, berkDev] = [key(), key(), key(), key(), key()]
  const secret = proto.newSecret()
  const offer = proto.linkOffer(ext.pk, secret, 'Chrome (Windows)')
  expect(proto.parseLinkOffer(offer).device).toBe(ext.pk)
  const r = rust({ op: 'grant', sk: phone.hex, offer, identity: me.pk, contact: berk.pk, contact_device: berkDev.pk })
  expect(r.name).toBe('Chrome (Windows)')
  const { rumor, senderDevice } = proto.openWrap(ext.sk, r.wraps[0])
  expect(senderDevice).toBe(phone.pk)
  const g = proto.readLinkGrant(rumor, secret)
  expect(g.identity).toBe(me.pk)
  expect(g.kick_id).toBe(42)
  expect(g.contacts[0].devices).toEqual([berkDev.pk])
  expect(g.history[0].messages[0].text).toBe('selam')
  expect(proto.readLinkGrant(rumor, proto.newSecret())).toBeNull()
})

test('directories and safety codes match', () => {
  const [id, dev, other] = [key(), key(), key()]
  const ev = rust({ op: 'directory', sk: id.hex, device: dev.pk })
  const p = proto.parseDirectory(ev)
  expect(p.identity).toBe(id.pk)
  expect(p.directory.kick_id).toBe(42)
  expect(p.directory.devices[0].pk).toBe(dev.pk)
  ev.content = ev.content.replace('"kick_id":42', '"kick_id":43')
  expect(proto.parseDirectory(ev)).toBeNull()
  const r = rust({ op: 'safety', a: id.pk, b: other.pk })
  expect(proto.safetyCode(id.pk, other.pk)).toBe(r.code)
  expect(proto.safetyCode(other.pk, id.pk)).toBe(r.code)
})

test('bio codes match', () => {
  for (const kickId of [1, 42, 98765432101]) {
    const id = key()
    const r = rust({ op: 'bio', identity: id.pk, kick_id: kickId })
    const code = proto.bioCode(id.pk, kickId)
    expect(code).toBe(r.code)
    expect(code).toHaveLength(16)
    expect(proto.bioHasCode(`streamer | ${code.toUpperCase().slice(0, 8)}-${code.slice(8)}`, code)).toBe(true)
    expect(proto.bioHasCode('streamer', code)).toBe(false)
  }
})

test('presence goes both ways', () => {
  const [aliId, aliDev, berkId, berkDev] = [key(), key(), key(), key()]
  const w = proto.sealPresence(aliDev.sk, aliId.pk, berkId.pk, { online: true, seen: 5, ask: true }, [berkDev.pk])
  expect(w[0].event.kind).toBe(proto.KIND_EPHEMERAL_WRAP)
  const r = rust({ op: 'presence_open', sk: berkDev.hex, wrap: w[0].event })
  expect(r).toEqual({ from: aliId.pk, device: aliDev.pk, to: berkId.pk, control: { t: 'presence', online: true, seen: 5, ask: true } })
  const back = rust({ op: 'presence_seal', sk: berkDev.hex, me: berkId.pk, peer: aliId.pk, to: aliDev.pk })
  const p = proto.openPresence(aliDev.sk, back)
  expect(p).toEqual({ senderDevice: berkDev.pk, senderIdentity: berkId.pk, to: aliId.pk, control: { online: true, seen: 1700000000, ask: true } })
  expect(() => proto.openPresence(key().sk, back)).toThrow()
})

test('receipts go both ways', () => {
  const [aliId, aliDev, berkId, berkDev] = [key(), key(), key(), key()]
  const ids = ['b'.repeat(64), 'c'.repeat(64)]
  const w = proto.sealControl(aliDev.sk, aliId.pk, berkId.pk, { t: 'receipt', read: false, ids }, [berkDev.pk])
  const r = rust({ op: 'control_open', sk: berkDev.hex, wrap: w[0].event })
  expect(r).toEqual({ from: aliId.pk, device: aliDev.pk, to: berkId.pk, control: { t: 'receipt', read: false, ids } })
  const back = rust({ op: 'receipt_seal', sk: berkDev.hex, me: berkId.pk, peer: aliId.pk, to: aliDev.pk })
  const got = proto.readReceipt(proto.openWrap(aliDev.sk, back).rumor)
  expect(got).toEqual({ senderDevice: berkDev.pk, senderIdentity: berkId.pk, to: aliId.pk, read: true, ids: ['a'.repeat(64)] })
})

test('push endpoints read the same both ways', () => {
  const [aliId, aliDev, berkId, berkDev] = [key(), key(), key(), key()]
  const url = 'https://ntfy.example/upXYZ'
  const on = rust({ op: 'push_seal', sk: berkDev.hex, me: berkId.pk, peer: aliId.pk, to: aliDev.pk, url })
  expect(proto.readPush(proto.openWrap(aliDev.sk, on).rumor)).toEqual({ senderDevice: berkDev.pk, senderIdentity: berkId.pk, to: aliId.pk, url })
  const off = rust({ op: 'push_seal', sk: berkDev.hex, me: berkId.pk, peer: aliId.pk, to: aliDev.pk })
  expect(proto.readPush(proto.openWrap(aliDev.sk, off).rumor).url).toBe(null)
  // Not https: never POSTed to.
  const bad = rust({ op: 'push_seal', sk: berkDev.hex, me: berkId.pk, peer: aliId.pk, to: aliDev.pk, url: 'http://10.0.0.1/x' })
  expect(proto.readPush(proto.openWrap(aliDev.sk, bad).rumor).url).toBe(null)
  // Sealed here, read the same there.
  const w = proto.sealControl(aliDev.sk, aliId.pk, berkId.pk, { t: 'push', url }, [berkDev.pk])
  expect(rust({ op: 'control_open', sk: berkDev.hex, wrap: w[0].event }).control).toEqual({ t: 'push', url })
})

test('a key exported here opens in Rust and the other way, and directories signed here parse there', () => {
  const id = key()
  const text = proto.exportKey(id.sk, 'uzun bir parola 1')
  expect(text.startsWith(proto.KEY_PREFIX)).toBe(true)
  expect(rust({ op: 'key_open', text, password: 'uzun bir parola 1' }).identity).toBe(id.pk)
  const back = rust({ op: 'key_seal', sk: id.hex, password: 'başka parola 22' })
  expect(getPublicKey(proto.importKey(back.text, 'başka parola 22'))).toBe(id.pk)
  expect(() => proto.importKey(back.text, 'yanlış')).toThrow('wrong password')
  expect(() => proto.importKey('selam', 'x')).toThrow('not a key')
  const dev = key()
  const ev = proto.directoryEvent(id.sk, { kick_id: 42, kick_name: 'ali', devices: [{ pk: dev.pk, name: 'Chrome', added: 1 }] })
  expect(rust({ op: 'parse_directory', event: ev })).toEqual({ identity: id.pk, kick_id: 42, devices: [dev.pk] })
})

test('post-quantum wraps: the same ML-KEM keys from a seed, and hybrid wraps open both ways', () => {
  const [aliId, aliDev, berkId, berkDev] = [key(), key(), key(), key()]
  const seed = proto.newKem(1)
  const kem = proto.kemPublic(seed)
  expect(rust({ op: 'kem_public', seed: seed.seed }).kem).toBe(kem)
  // Here → Rust, to Berk's ML-KEM key.
  const out = proto.sealMessage(aliDev.sk, aliId.pk, berkId.pk, 'kuantum 🔐', null, [{ pk: berkDev.pk, kem }])
  expect(out.wraps[0].event.content.startsWith('pq1.')).toBe(true)
  expect(out.wraps[0].event.tags.some((t) => t[0] === 'expiration')).toBe(true)
  expect(rust({ op: 'open', sk: berkDev.hex, kem_seed: seed.seed, wrap: out.wraps[0].event }).text).toBe('kuantum 🔐')
  // Rust → here.
  const aliSeed = proto.newKem(1)
  const r = rust({ op: 'seal', sk: berkDev.hex, me: berkId.pk, peer: aliId.pk, text: 'naber', to: aliDev.pk, kem: proto.kemPublic(aliSeed) })
  expect(r.wrap.content.startsWith('pq1.')).toBe(true)
  const { rumor } = proto.openWrap(aliDev.sk, r.wrap, [aliSeed])
  expect(proto.readMessage(rumor).text).toBe('naber')
  // The key gone: shut.
  expect(() => proto.openWrap(aliDev.sk, r.wrap, [proto.newKem(2)])).toThrow()
  // Presence, hybrid, Rust → here.
  const p = rust({ op: 'presence_seal', sk: berkDev.hex, me: berkId.pk, peer: aliId.pk, to: aliDev.pk, kem: proto.kemPublic(aliSeed) })
  expect(p.content.startsWith('pq1.')).toBe(true)
  expect(proto.openPresence(aliDev.sk, p, [aliSeed]).control.online).toBe(true)
})

test('a wrong message key is told the same way both sides read it', () => {
  const [aliId, aliDev, berkId, berkDev] = [key(), key(), key(), key()]
  const id = 'd'.repeat(64)
  const w = proto.sealControl(aliDev.sk, aliId.pk, berkId.pk, { t: 'key_rejected', id, left: 2 }, [berkDev.pk])
  const r = rust({ op: 'control_open', sk: berkDev.hex, wrap: w[0].event })
  expect(r).toEqual({ from: aliId.pk, device: aliDev.pk, to: berkId.pk, control: { t: 'key_rejected', id, left: 2 } })
  const got = proto.readKeyRejected(proto.openWrap(berkDev.sk, w[0].event).rumor)
  expect(got).toEqual({ senderDevice: aliDev.pk, senderIdentity: aliId.pk, to: berkId.pk, id, left: 2 })
})
