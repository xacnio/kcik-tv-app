# KCIKTV Messenger (Chrome extension)

End-to-end encrypted messages with other KCIKTV users on kick.com. The extension is a **linked
device** of your account in the KCIKTV Android app: the phone keeps the identity key and lists
this browser in its signed directory; the browser gets its own device key, the contacts and the
history.

- Protocol: the same as `crates/kciktv-messenger` (NIP-17 messages, NIP-59 gift wraps, NIP-44,
  directories as kind 30078). `tests/interop.test.js` checks it against the Rust crate.
- Storage: sealed with a non-extractable AES-GCM key kept in IndexedDB.
- Relays: damus, nos.lol, primal (the app's defaults).

## Build

```sh
bun install
bun run build          # → dist/
```

Chrome → `chrome://extensions` → Developer mode → **Load unpacked** → `dist/`.

## Link

1. Open kick.com, click the lock button (bottom left): a QR code shows.
2. Phone: KCIKTV → Chats → Encrypted messages → Devices → **Link a device**, scan it.

## Test

```sh
cargo build -p kciktv-messenger --example interop
bun test
```
