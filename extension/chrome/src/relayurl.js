// Relay addresses, as `kciktv-messenger/src/proto.rs` checks them (`relay_url_ok`, `clean_relays`).
// No dependencies: the settings screen checks what the user types with the same rule.

/** Relays a directory may name (more are dropped; four times as many: the directory is refused). */
export const MAX_DIRECTORY_RELAYS = 8
/** At most this many relays of the user's own. */
export const MAX_RELAYS = 12

const WS_EDGES = /^\p{White_Space}+|\p{White_Space}+$/gu
/** Trimmed as Rust's `str::trim` does (Unicode white space). */
export const trimSpace = (s) => String(s).replace(WS_EDGES, '')
/** Without the trailing slashes. */
export const trimSlash = (s) => String(s).replace(/\/+$/, '')
/** ASCII letters lowered only (as Rust's `to_ascii_lowercase`). */
export const asciiLower = (s) => String(s).replace(/[A-Z]/g, (c) => c.toLowerCase())
/** The same relay: equal ignoring ASCII case and a trailing slash. */
export const sameRelay = (a, b) => asciiLower(trimSlash(a)) === asciiLower(trimSlash(b))

const ipv4 = (s) => /^\d{1,3}(\.\d{1,3}){3}$/.test(s) && s.split('.').every((o) => Number(o) <= 255 && (o === '0' || !o.startsWith('0')))

/** A relay address fit to connect to: wss:// (ws:// only when `plain` is allowed), a host name with a
 *  dot, not localhost or an IP address (a stranger's directory must not point at the local network).
 *  `plain` (the user's own list): ws:// or wss:// with anything after it. */
export function relayUrlOk(url, plain = false) {
  if (typeof url !== 'string') return false
  let rest
  if (url.startsWith('wss://')) rest = url.slice(6)
  else if (plain && url.startsWith('ws://')) rest = url.slice(5)
  else return false
  if (new TextEncoder().encode(url).length > 200 || /[\p{White_Space}\p{Cc}]/u.test(url)) return false
  if (plain) return rest.length > 0
  let host = rest.split(/[/?#]/)[0]
  const at = host.lastIndexOf('@')
  if (at >= 0) host = host.slice(at + 1)
  let name = host
  const colon = host.lastIndexOf(':')
  if (colon >= 0 && /^[0-9]*$/.test(host.slice(colon + 1))) name = host.slice(0, colon)
  name = asciiLower(name.replace(/\.+$/, ''))
  const tld = name.slice(name.lastIndexOf('.') + 1)
  return (
    name.length > 0 &&
    name.includes('.') &&
    !name.startsWith('[') &&
    !ipv4(name) &&
    !['.localhost', '.local', '.internal', '.lan'].some((s) => name.endsWith(s)) &&
    /^[a-z0-9.-]+$/.test(name) &&
    // A real top-level domain (a numeric one may be read as an address: 0x7f.1).
    tld.length >= 2 &&
    /^[a-z]/.test(tld)
  )
}

/** Public wss:// relays of a list, without repeats, at most MAX_DIRECTORY_RELAYS. */
export function cleanRelays(relays) {
  const out = []
  for (const r0 of Array.isArray(relays) ? relays : []) {
    if (typeof r0 !== 'string') continue
    const r = trimSlash(trimSpace(r0))
    if (relayUrlOk(r, false) && !out.some((x) => asciiLower(x) === asciiLower(r))) {
      out.push(r)
      if (out.length === MAX_DIRECTORY_RELAYS) break
    }
  }
  return out
}

/** The user's own list (ws:// allowed: a relay of one's own), without repeats, at most MAX_RELAYS. */
export function cleanOwnRelays(relays) {
  const out = []
  for (const r0 of Array.isArray(relays) ? relays : []) {
    if (typeof r0 !== 'string') continue
    const r = trimSlash(trimSpace(r0))
    if (relayUrlOk(r, true) && !out.some((x) => asciiLower(x) === asciiLower(r))) out.push(r)
  }
  return out.slice(0, MAX_RELAYS)
}

/** What the user typed into "Add" against their list → { url } to add, { error: 'bad' | 'have' | 'full' },
 *  or null (nothing typed). A bare host is taken as wss://. */
export function relayToAdd(typed, list) {
  const t = trimSpace(typed || '')
  if (!t) return null
  const url = trimSlash(t.includes('://') ? t : `wss://${t}`)
  if (!relayUrlOk(url, true)) return { error: 'bad' }
  if (list.some((u) => asciiLower(u) === asciiLower(url))) return { error: 'have' }
  if (list.length >= MAX_RELAYS) return { error: 'full' }
  return { url }
}
