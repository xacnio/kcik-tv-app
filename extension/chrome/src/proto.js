// The KCIKTV messenger protocol, mirroring `kciktv-messenger/src/proto.rs`; keep the two in step
// (tests/proto.test.js checks vectors the Rust tests print).

import { finalizeEvent, generateSecretKey, getEventHash, getPublicKey, verifyEvent, nip44, nip59 } from 'nostr-tools'
import { sha256, sha512 } from '@noble/hashes/sha2.js'
import * as nip49 from 'nostr-tools/nip49'
import { ml_kem768 } from '@noble/post-quantum/ml-kem.js'
import { hmac } from '@noble/hashes/hmac.js'
import { bytesToHex, hexToBytes } from '@noble/hashes/utils.js'
import { cleanRelays, MAX_DIRECTORY_RELAYS } from './relayurl.js'

export { cleanRelays, MAX_DIRECTORY_RELAYS, relayUrlOk } from './relayurl.js'

export const DIRECTORY_D = 'kciktv:devices'
export const FROM_TAG = 'kciktv-from'
/** Inside a message (encrypted): the receiver's message key, when they ask strangers for one. */
export const KEY_TAG = 'kciktv-key'
export const APP = 'kciktv'
export const MAX_DEVICES = 8
export const KIND_DIRECTORY = 30078
export const KIND_DM = 14
export const KIND_WRAP = 1059
/** A link grant's rumor (never published bare: only inside a gift wrap). */
export const KIND_LINK = 7078
export const LINK_TAG = 'kciktv-link'
export const LINK_PREFIX = 'kciktv-link:1:'
export const KIND_CONTROL = 7079
/** Presence goes in an ephemeral wrap: relays pass it on and keep nothing. */
export const KIND_EPHEMERAL_WRAP = 21059
const KIND_SEAL = 13
/** A message longer than this (characters) is dropped (the composers stop at 4000). */
export const MAX_TEXT_CHARS = 8000
/** A directory device's ML-KEM key (base64) longer than this is refused (ML-KEM-768: 1580). */
export const MAX_KEM_CHARS = 1600
/** How far ahead of this clock a signed time may be (directories, the inbox's `since`). */
export const MAX_SKEW = 900

const isHex64 = (s) => typeof s === 'string' && /^[0-9a-f]{64}$/.test(s)
const kickTag = (kickId) => `kick:${kickId}`
const now = () => Math.floor(Date.now() / 1000)

/** A Kick username as Kick allows them: 2 to 25 ASCII letters, digits or underscores. */
export const kickNameOk = (s) => typeof s === 'string' && /^[A-Za-z0-9_]{2,25}$/.test(s)
export const kickIdOk = (n) => Number.isSafeInteger(n) && n > 0
/** Characters as Rust counts them (code points, not UTF-16 units). */
export const textChars = (s) => {
  let n = 0
  for (const _ of s) n++
  return n
}

/** A directory event → { identity, directory, createdAt }, or null when it isn't a valid one. */
export function parseDirectory(event, at = now()) {
  if (!event || event.kind !== KIND_DIRECTORY || !verifyEvent(event)) return null
  // Dated far ahead it would outrank every later directory of theirs.
  if (event.created_at > at + MAX_SKEW) return null
  const d = event.tags.find((t) => t[0] === 'd')
  if (!d || d[1] !== DIRECTORY_D) return null
  let dir
  try {
    dir = JSON.parse(event.content)
  } catch {
    return null
  }
  if (!dir || typeof dir !== 'object') return null
  // Relays it names that are not public wss:// ones are dropped (a directory can't send anyone to the local network).
  if (dir.relays !== undefined) {
    if (!Array.isArray(dir.relays) || !dir.relays.every((r) => typeof r === 'string')) return null
    if (dir.relays.length > 4 * MAX_DIRECTORY_RELAYS) return null
  }
  dir.relays = cleanRelays(dir.relays)
  if (dir.app !== APP || !Array.isArray(dir.devices)) return null
  if (dir.devices.length === 0 || dir.devices.length > MAX_DEVICES) return null
  if (!kickIdOk(dir.kick_id) || !kickNameOk(dir.kick_name)) return null
  const tagged = kickTag(dir.kick_id)
  if (!event.tags.some((t) => t[0] === 'i' && t[1] === tagged)) return null
  const deviceOk = (x) =>
    !!x &&
    isHex64(x.pk) &&
    typeof x.name === 'string' &&
    Number.isSafeInteger(x.added) &&
    x.added >= 0 &&
    (x.kem == null || (typeof x.kem === 'string' && x.kem.length <= MAX_KEM_CHARS))
  if (!dir.devices.every(deviceOk)) return null
  return { identity: event.pubkey, directory: dir, createdAt: event.created_at }
}

export const directoryFilterByKick = (kickId) => ({ kinds: [KIND_DIRECTORY], '#d': [DIRECTORY_D], '#i': [kickTag(kickId)] })
export const directoryFilterByIdentity = (ids) => ({ kinds: [KIND_DIRECTORY], '#d': [DIRECTORY_D], authors: ids })
export function inboxFilter(device, since) {
  const f = { kinds: [KIND_WRAP], '#p': [device] }
  if (since > 0) f.since = Math.max(0, since - (2 * 24 * 3600 + 600))
  return f
}

/** Sealed by this device for each of `recipients` (device keys). → { id, createdAt, wraps: [{ to, event }] } */
export function sealMessage(deviceSk, me, peer, text, replyTo, recipients, key = null) {
  const tags = [['p', peer], [FROM_TAG, me]]
  if (replyTo) tags.push(['e', replyTo])
  if (key) tags.push([KEY_TAG, String(key)])
  const rumor = { kind: KIND_DM, created_at: now(), content: text, tags, pubkey: getPublicKey(deviceSk) }
  rumor.id = getEventHash(rumor)
  const wraps = recipients.map(target).map((to) => ({ to: to.pk, event: wrapRumor(deviceSk, rumor, to, KIND_WRAP, EXPIRE_MESSAGE) }))
  return { id: rumor.id, createdAt: rumor.created_at, wraps }
}

/** A gift wrap for this device → { rumor, senderDevice } (throws when it isn't for us or was tampered with). */
export function openWrap(deviceSk, wrap, kems = []) {
  if (wrap.kind !== KIND_WRAP) throw new Error('not a gift wrap')
  return openAnyWrap(deviceSk, kems, wrap)
}

/** A message rumor → { id, createdAt, senderDevice, senderIdentity, to, text, replyTo } or null. */
export function readMessage(rumor) {
  if (rumor.kind !== KIND_DM || !Array.isArray(rumor.tags) || !Number.isSafeInteger(rumor.created_at)) return null
  if (typeof rumor.content !== 'string' || textChars(rumor.content) > MAX_TEXT_CHARS) return null
  let from = null
  let to = null
  let replyTo = null
  let key = null
  for (const t of rumor.tags) {
    if (t.length < 2) continue
    if (t[0] === FROM_TAG && isHex64(t[1])) from = t[1]
    else if (t[0] === 'p' && to === null && isHex64(t[1])) to = t[1]
    else if (t[0] === 'e' && isHex64(t[1])) replyTo = t[1]
    else if (t[0] === KEY_TAG && key === null) key = String(t[1])
  }
  if (!from || !to) return null
  const id = getEventHash(rumor)
  return { id, createdAt: rumor.created_at, senderDevice: rumor.pubkey, senderIdentity: from, to, text: rumor.content, replyTo, key }
}

/** The 60-digit safety code, the same on both sides: 12 groups of 5 split by spaces. */
export function safetyCode(a, b) {
  const [x, y] = a <= b ? [a, b] : [b, a]
  const prefix = new TextEncoder().encode('kciktv-safety-v1')
  const input = new Uint8Array(prefix.length + 64)
  input.set(prefix, 0)
  input.set(hexToBytes(x), prefix.length)
  input.set(hexToBytes(y), prefix.length + 32)
  let digest = sha512(input)
  for (let i = 0; i < 4096; i++) digest = sha512(digest)
  const groups = []
  for (let i = 0; i < 12; i++) {
    let n = 0n
    for (let j = 0; j < 5; j++) n = (n << 8n) | BigInt(digest[i * 5 + j])
    groups.push((n % 100000n).toString().padStart(5, '0'))
  }
  return groups.join(' ')
}

/** What this device shows as a QR code for the phone to scan. */
export function linkOffer(devicePk, secret, name) {
  const clean = String(name).replace(/[^\x20-\x7E]/g, '').replace(/:/g, ' ').trim().slice(0, 40) || 'Browser'
  return `${LINK_PREFIX}${devicePk}:${secret}:${clean}`
}

export function parseLinkOffer(s) {
  if (typeof s !== 'string' || !s.startsWith(LINK_PREFIX)) return null
  const [pk, secret, ...rest] = s.slice(LINK_PREFIX.length).split(':')
  if (!isHex64(pk) || !/^[0-9a-f]{32}$/.test(secret || '')) return null
  return { device: pk, secret, name: rest.join(':').trim() || 'Browser' }
}

export const newSecret = () => bytesToHex(crypto.getRandomValues(new Uint8Array(16)))

/** A link grant rumor for us → its grant ({ identity, kick_id, kick_name, contacts, history, part, parts }) or null. */
export function readLinkGrant(rumor, secret) {
  if (rumor.kind !== KIND_LINK) return null
  if (!rumor.tags.some((t) => t[0] === LINK_TAG && t[1] === secret)) return null
  try {
    const g = JSON.parse(rumor.content)
    if (!g || g.v !== 1 || !isHex64(g.identity)) return null
    return g
  } catch {
    return null
  }
}

export { finalizeEvent, getPublicKey, verifyEvent }

// ---------------------------------------------------------------- Kick bio code

const BIO_ALPHABET = '0123456789abcdefghjkmnpqrstvwxyz'
export const BIO_CODE_LEN = 16

/** The code a user puts in their Kick bio (16 plain letters and digits): the same as the app's. */
export function bioCode(identity, kickId) {
  const prefix = new TextEncoder().encode('kick-bio-v1')
  const id = new Uint8Array(8)
  new DataView(id.buffer).setBigInt64(0, BigInt(kickId))
  const d = sha256(new Uint8Array([...prefix, ...hexToBytes(identity), ...id]))
  let bits = 0n
  for (const b of d.slice(0, 10)) bits = (bits << 8n) | BigInt(b)
  let out = ''
  for (let i = 0; i < BIO_CODE_LEN; i++) out += BIO_ALPHABET[Number((bits >> BigInt(75 - 5 * i)) & 31n)]
  return out
}

/** Whether a bio carries a code (any case, any dashes or spaces). */
export function bioHasCode(bio, code) {
  const flat = String(bio || '').toLowerCase().replace(/[^a-z0-9]/g, '')
  return !!code && flat.includes(code.toLowerCase())
}

/** A presence ({ online, seen, ask }) for each of `recipients`, as ephemeral wraps. → [{ to, event }] */
export function sealPresence(deviceSk, me, peer, presence, recipients) {
  const content = JSON.stringify({ t: 'presence', online: !!presence.online, seen: presence.seen || 0, ask: !!presence.ask })
  const rumor = { kind: KIND_CONTROL, created_at: now(), content, tags: [['p', peer], [FROM_TAG, me]], pubkey: getPublicKey(deviceSk) }
  rumor.id = getEventHash(rumor)
  return recipients.map(target).map((to) => ({ to: to.pk, event: wrapRumor(deviceSk, rumor, to, KIND_EPHEMERAL_WRAP, 0) }))
}

/** An ephemeral wrap for this device → { senderDevice, senderIdentity, to, control } (throws when it isn't). */
export function openPresence(deviceSk, wrap, kems = []) {
  if (wrap.kind !== KIND_EPHEMERAL_WRAP) throw new Error('not an ephemeral wrap')
  const { rumor } = openAnyWrap(deviceSk, kems, wrap)
  if (rumor.kind !== KIND_CONTROL) throw new Error('bad rumor')
  let from = null
  let to = null
  for (const t of rumor.tags || []) {
    if (t[0] === FROM_TAG && isHex64(t[1])) from = t[1]
    else if (t[0] === 'p' && to === null && isHex64(t[1])) to = t[1]
  }
  const control = JSON.parse(rumor.content)
  if (!from || !to || !control || control.t !== 'presence') throw new Error('not a presence')
  return { senderDevice: rumor.pubkey, senderIdentity: from, to, control: { online: !!control.online, seen: Number(control.seen) || 0, ask: !!control.ask } }
}

/** A control ({ t: 'receipt', read, ids }) as ordinary gift wraps (relays keep them). → [{ to, event }] */
export function sealControl(deviceSk, me, peer, control, recipients) {
  const rumor = { kind: KIND_CONTROL, created_at: now(), content: JSON.stringify(control), tags: [['p', peer], [FROM_TAG, me]], pubkey: getPublicKey(deviceSk) }
  rumor.id = getEventHash(rumor)
  return recipients.map(target).map((to) => ({ to: to.pk, event: wrapRumor(deviceSk, rumor, to, KIND_WRAP, EXPIRE_CONTROL) }))
}

/** A linked device's ML-KEM key ({ t: 'device_kem', kem }) from a rumor, or null. */
export function readDeviceKem(rumor) {
  if (rumor.kind !== KIND_CONTROL) return null
  let from = null
  for (const t of rumor.tags || []) if (t[0] === FROM_TAG && isHex64(t[1])) from = t[1]
  let c
  try {
    c = JSON.parse(rumor.content)
  } catch {
    return null
  }
  if (!from || !c || c.t !== 'device_kem' || typeof c.kem !== 'string' || c.kem.length > 2048) return null
  return { senderDevice: rumor.pubkey, senderIdentity: from, kem: c.kem }
}

/** Who may write and my message key, from my other device → { senderDevice, senderIdentity, policy, key, blocked, at } or null. */
export function readPrivacy(rumor) {
  if (rumor.kind !== KIND_CONTROL) return null
  let from = null
  for (const t of rumor.tags || []) if (t[0] === FROM_TAG && isHex64(t[1])) from = t[1]
  let c
  try {
    c = JSON.parse(rumor.content)
  } catch {
    return null
  }
  if (!from || !c || c.t !== 'privacy' || typeof c.policy !== 'string') return null
  const key = typeof c.key === 'string' && /^\d{4}$/.test(c.key) ? c.key : null
  const blocked = Array.isArray(c.blocked) ? c.blocked.filter(isHex64).slice(0, 500) : []
  return { senderDevice: rumor.pubkey, senderIdentity: from, policy: c.policy, key, blocked, at: Number(c.at) || 0 }
}

/** A receipt rumor → { senderDevice, senderIdentity, to, read, ids } or null. */
export function readReceipt(rumor) {
  if (rumor.kind !== KIND_CONTROL) return null
  let from = null
  let to = null
  for (const t of rumor.tags || []) {
    if (t[0] === FROM_TAG && isHex64(t[1])) from = t[1]
    else if (t[0] === 'p' && to === null && isHex64(t[1])) to = t[1]
  }
  let c
  try {
    c = JSON.parse(rumor.content)
  } catch {
    return null
  }
  if (!from || !to || !c || c.t !== 'receipt' || !Array.isArray(c.ids)) return null
  return { senderDevice: rumor.pubkey, senderIdentity: from, to, read: !!c.read, ids: c.ids.filter((x) => typeof x === 'string').slice(0, 60) }
}

/** "Your message key was wrong" ({ t: 'key_rejected', id, left }) from a rumor, or null. */
export function readKeyRejected(rumor) {
  if (rumor.kind !== KIND_CONTROL) return null
  let from = null
  let to = null
  for (const t of rumor.tags || []) {
    if (t[0] === FROM_TAG && isHex64(t[1])) from = t[1]
    else if (t[0] === 'p' && to === null && isHex64(t[1])) to = t[1]
  }
  let c
  try {
    c = JSON.parse(rumor.content)
  } catch {
    return null
  }
  if (!from || !to || !c || c.t !== 'key_rejected' || typeof c.id !== 'string') return null
  const left = Math.max(0, Math.min(255, Number(c.left) | 0))
  return { senderDevice: rumor.pubkey, senderIdentity: from, to, id: c.id.slice(0, 128), left }
}

/** Whether a push endpoint is one to POST to: https, no spaces, not too long, and a public host name
 *  (no IP literal, localhost, single label or local-network suffix), as the app checks. */
export function pushUrlOk(u) {
  if (typeof u !== 'string' || u.length > 1024 || u.length <= 9 || !u.startsWith('https://') || /[\s\x00-\x1f\x7f-\x9f]/.test(u)) return false
  const rest = u.slice('https://'.length)
  const end = rest.search(/[/?#]/)
  const authority = end < 0 ? rest : rest.slice(0, end)
  if (authority.includes('@') || authority.startsWith('[')) return false
  let host = authority
  const colon = authority.lastIndexOf(':')
  if (colon >= 0) {
    if (!/^\d+$/.test(authority.slice(colon + 1))) return false
    host = authority.slice(0, colon)
  }
  host = host.replace(/\.$/, '').toLowerCase()
  if (!/^[a-z0-9.-]+$/.test(host)) return false
  const labels = host.split('.')
  if (labels.length < 2 || labels.some((l) => !l)) return false
  // A numeric last label is an IPv4 literal in some form (no top-level domain is all digits).
  if (/^\d+$/.test(labels[labels.length - 1])) return false
  return !['localhost', 'local', 'lan', 'internal', 'home.arpa'].some((s) => host === s || host.endsWith('.' + s))
}

/** A push control (where to wake a device; none: stop) → { senderDevice, senderIdentity, to, url } or null. */
export function readPush(rumor) {
  if (rumor.kind !== KIND_CONTROL) return null
  let from = null
  let to = null
  for (const t of rumor.tags || []) {
    if (t[0] === FROM_TAG && isHex64(t[1])) from = t[1]
    else if (t[0] === 'p' && to === null && isHex64(t[1])) to = t[1]
  }
  let c
  try {
    c = JSON.parse(rumor.content)
  } catch {
    return null
  }
  if (!from || !to || !c || c.t !== 'push') return null
  return { senderDevice: rumor.pubkey, senderIdentity: from, to, url: pushUrlOk(c.url) ? c.url : null }
}

/** The directory a key holder signs: { kick_id, kick_name, devices: [{ pk, name, added }] }. */
export function directoryEvent(identitySk, { kick_id, kick_name, devices, key = false, relays = [] }) {
  const dir = { v: 1, app: APP, kick_id, kick_name, devices }
  // `key`: strangers need my message key (the key itself is never in it).
  if (key) dir.key = true
  // The relays this user reads (public wss:// ones only): a sender leaves their wraps there too.
  const named = cleanRelays(relays)
  if (named.length) dir.relays = named
  const content = JSON.stringify(dir)
  return finalizeEvent(
    { kind: KIND_DIRECTORY, created_at: now(), content, tags: [['d', DIRECTORY_D], ['i', kickTag(kick_id)], ['t', APP]] },
    identitySk,
  )
}

/** The identity key sealed under a password (NIP-49: scrypt + XChaCha20-Poly1305), as the app's. */
export const KEY_PREFIX = 'kciktv-key:1:'

export function exportKey(identitySk, password) {
  return KEY_PREFIX + nip49.encrypt(identitySk, password, 16, 2)
}

/** → the secret key (bytes); throws Error('not a key') or Error('wrong password'). */
export function importKey(text, password) {
  let t = String(text || '').trim()
  if (t.startsWith(KEY_PREFIX)) t = t.slice(KEY_PREFIX.length)
  if (!/^ncryptsec1[02-9ac-hj-np-z]+$/.test(t)) throw new Error('not a key')
  try {
    return nip49.decrypt(t, password)
  } catch {
    throw new Error('wrong password')
  }
}

// ---------------------------------------------------------------- the wrap layer (post-quantum hybrid)

/** Messages stay on relays that honour NIP-40 this long; receipts and link grants less. */
export const EXPIRE_MESSAGE = 21 * 86400
export const EXPIRE_CONTROL = 7 * 86400
export const EXPIRE_LINK = 86400
/** A device makes a new ML-KEM key this often and forgets one this old (forward secrecy). */
export const KEM_ROTATE = 7 * 86400
export const KEM_KEEP = 35 * 86400
const PQ_PREFIX = 'pq1.'
const PQ_SALT = new TextEncoder().encode('kciktv-pq-v1')

const b64 = (u8) => {
  let s = ''
  for (let i = 0; i < u8.length; i += 0x8000) s += String.fromCharCode(...u8.subarray(i, i + 0x8000))
  return btoa(s)
}
const unb64 = (s) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0))
const kemKid = (ek) => bytesToHex(sha256(ek).slice(0, 8))

/** A recipient: a device key (hex) or { pk, kem } (its ML-KEM key, base64, when it has one). */
const target = (r) => (typeof r === 'string' ? { pk: r, kem: null } : { pk: r.pk, kem: r.kem || null })

const kemCache = new Map()
/** An ML-KEM-768 key pair from its seed (d || z, hex), as the app makes it. */
export function kemKeys(seedHex) {
  let k = kemCache.get(seedHex)
  if (!k) {
    k = ml_kem768.keygen(hexToBytes(seedHex))
    kemCache.set(seedHex, k)
  }
  return k
}
export const newKem = (at) => ({ seed: bytesToHex(crypto.getRandomValues(new Uint8Array(64))), created: at })
export const kemPublic = (k) => b64(kemKeys(k.seed).publicKey)

function hybridKey(ck, ss) {
  const ikm = new Uint8Array(64)
  ikm.set(ck, 0)
  ikm.set(ss, 32)
  return hmac(sha256, PQ_SALT, ikm)
}

/** How far in the past a wrap's time may be put (NIP-59). */
const TWEAK_MAX = 2 * 86400

/** NIP-59 times: a little in the past, at random. */
function tweaked() {
  const r = crypto.getRandomValues(new Uint32Array(1))[0]
  return now() - (r % TWEAK_MAX)
}

/** The rumor sealed for `to`, wrapped under a one-time key; hybrid (ECDH + ML-KEM-768) when `to` has a key. */
export function wrapRumor(deviceSk, rumor, to, kind, expire) {
  const seal = nip59.createSeal(rumor, deviceSk, to.pk)
  const k = generateSecretKey()
  const ck = nip44.getConversationKey(k, to.pk)
  let content
  if (to.kem) {
    const ek = unb64(to.kem)
    const { cipherText, sharedSecret } = ml_kem768.encapsulate(ek)
    content = `${PQ_PREFIX}${kemKid(ek)}.${b64(cipherText)}.${nip44.encrypt(JSON.stringify(seal), hybridKey(ck, sharedSecret))}`
  } else {
    content = nip44.encrypt(JSON.stringify(seal), ck)
  }
  const created_at = tweaked()
  const tags = [['p', to.pk]]
  // Anchored to the tweaked time so the real one doesn't show; the slack keeps the full lifetime.
  if (expire) tags.push(['expiration', String(created_at + expire + TWEAK_MAX)])
  return finalizeEvent({ kind, created_at, content, tags }, k)
}

/** A wrap for this device (either kind) → { rumor, senderDevice }; throws when it isn't ours or was tampered with. */
export function openAnyWrap(deviceSk, kems, wrap) {
  if (!verifyEvent(wrap)) throw new Error('wrap signature')
  const ck = nip44.getConversationKey(deviceSk, wrap.pubkey)
  let sealJson
  if (wrap.content.startsWith(PQ_PREFIX)) {
    const rest = wrap.content.slice(PQ_PREFIX.length)
    const a = rest.indexOf('.')
    const b = rest.indexOf('.', a + 1)
    if (a < 0 || b < 0) throw new Error('pq wrap')
    const kid = rest.slice(0, a)
    const mine = (kems || []).map((x) => kemKeys(x.seed)).find((x) => kemKid(x.publicKey) === kid)
    if (!mine) throw new Error('no such ML-KEM key (expired)')
    const ss = ml_kem768.decapsulate(unb64(rest.slice(a + 1, b)), mine.secretKey)
    sealJson = nip44.decrypt(rest.slice(b + 1), hybridKey(ck, ss))
  } else {
    sealJson = nip44.decrypt(wrap.content, ck)
  }
  const seal = JSON.parse(sealJson)
  if (seal.kind !== KIND_SEAL || !verifyEvent(seal)) throw new Error('bad seal')
  const rumor = JSON.parse(nip44.decrypt(seal.content, nip44.getConversationKey(deviceSk, seal.pubkey)))
  const shaped =
    rumor &&
    Number.isSafeInteger(rumor.kind) &&
    Number.isSafeInteger(rumor.created_at) &&
    typeof rumor.content === 'string' &&
    Array.isArray(rumor.tags) &&
    rumor.tags.every((t) => Array.isArray(t) && t.every((x) => typeof x === 'string'))
  if (!shaped || rumor.pubkey !== seal.pubkey || getEventHash(rumor) !== rumor.id) throw new Error('bad rumor')
  return { rumor, senderDevice: seal.pubkey }
}
