# KCIKTV (Chrome extension)

Extra features for kick.com. The extension is a small platform: each feature is a module with its
own switch and settings. There is no separate options page: the same settings view lives in the
toolbar popup and in the hub on kick.com (the grid button in the messenger panel's header, inside
the extension frame). The first feature is the end-to-end encrypted messenger (below).

## Architecture

```
static/            manifest, popup.html, ui.html (the frames on kick.com), icons
src/
  background.js    service worker: settings, starts/stops features' worker side, answers the pages
  content.js       kick.com script: settings, route watching, starts/stops features' kick.com side
  main.js          kick.com page world: kick.com's own fetch for the messenger (pictures, emotes)
  ui.js            extension frames on kick.com: messenger panel, chat windows, settings hub
  popup.js         toolbar popup (the settings view, 380x560)
  settings.js      the settings store (chrome.storage.local, key `features`)
  strings.js       strings per language (en, tr); English is the fallback for missing keys
  icons.js         line icons (path data only)
  pages/
    settings-view.js  the settings view: Home (master switch, messenger, categories, About,
                      search) → a category (feature cards, settings in place) → About
    common.js         element helpers, the switch, the schema-driven controls
  features/
    index.js       CATEGORIES and FEATURES (definitions: plain data)
    schema.js      control types and value clamping
    validate.js    definition checks (run in tests and at worker start)
    runner.js      starts/stops hooks as the settings (and the page) say
    content.js     kick.com hooks by feature id
    background.js  worker hooks (and bridge/status/commands) by feature id
    panels.js      extra UI under a feature's settings in the settings view, by feature id
    messenger/     index.js (definition), content.js, background.js
  kick/            helpers for kick.com hooks: route.js, dom.js (observe, waitFor, listen),
                   style.js, context.js (the ctx a content hook gets)
  engine.js, proto.js, relay.js, kick.js, emoji.js   the messenger's core
```

A definition is plain data so every page can import the list; the hooks sit next to it and are
joined per context, so the kick.com script never bundles the worker's code and the reverse.

Settings: `{ version, enabled, features: { [id]: { enabled, settings } } }`. Every read and write
goes through the schemas (defaults filled in, values clamped). `MIGRATIONS` in `settings.js` takes
older stored versions forward. The master switch ("Enabled on kick.com") pauses every feature, on
kick.com and in the worker.

Security rules for features: anything interactive that touches secrets lives in an extension frame
(as the messenger does), never in the page; listeners on page elements go through `ctx.on`, which
drops events that aren't `isTrusted`; nothing acts on `window.postMessage` from the page. Extension
pages keep `script-src 'self'`; only `ui.html` is web accessible.

## Adding a feature

1. `src/features/<id>/index.js`, the definition:

   ```js
   export default {
     id: 'chat-font', category: 'chat', name: 'featChatFontName', description: 'featChatFontDesc',
     icon: ['M5 19l5-14 5 14', 'M7 14h6'], defaultEnabled: false,
     settings: [{ type: 'number', key: 'size', label: 'chatFontSize', default: 14, min: 10, max: 24, slider: true }],
   }
   ```

2. `src/features/<id>/content.js`, the kick.com hook (return a cleanup if `ctx` doesn't cover it):

   ```js
   export default (ctx) => {
     ctx.css(`#channel-chatroom { font-size: ${ctx.settings().size}px }`)
   }
   ```

3. Add the definition to `FEATURES` (`src/features/index.js`) and the hook to `CONTENT`
   (`src/features/content.js`); worker hooks go in `background.js`, settings-view panels in
   `panels.js`.
4. Add the strings to every table in `src/strings.js`; `bun test` checks the rest.

The menus pick the feature up by themselves. Hooks restart when a setting changes; set `live: true`
and use `ctx.onSettings(cb)` to handle changes in place. `match(route)` limits a feature to some
pages (it starts and stops as Kick navigates). The content ctx: `settings`, `onSettings`, `route`,
`onRoute`, `observe(selector, cb)`, `waitFor(selector)`, `css(text)`, `on(target, type, fn)`,
`interval`, `timeout`, `onCleanup`, `signal`, `t`.

Store listing text, permission justifications and the reviewer notes: `STORE.md`.

## Build

```sh
bun install
bun run build          # → dist/
bun run pack           # → dist/ and artifacts/KCIKTV_<version>_chrome.zip (the store upload)
```

Chrome → `chrome://extensions` → Developer mode → **Load unpacked** → `dist/`.

What ships is minified and has no comments, the CSS in the scripts too. Each script starts with the
copyright line (from `LICENSE`); the bundled libraries' licenses are in `LICENSES.txt`. The version is
the one in `static/manifest.json` and `package.json` (the build stops when they differ).

## Test

```sh
cargo build -p kciktv-messenger --example interop
bun test
```

## Messenger

End-to-end encrypted messages with other KCIKTV users on kick.com. The extension is a **linked
device** of your account in the KCIKTV Android app: the phone keeps the identity key and lists
this browser in its signed directory; the browser gets its own device key, the contacts and the
history.

- Protocol: the same as `crates/kciktv-messenger` (NIP-17 messages, NIP-59 gift wraps, NIP-44,
  directories as kind 30078). `tests/interop.test.js` checks it against the Rust crate.
- Storage: sealed with a non-extractable AES-GCM key kept in IndexedDB (storage key `kcm`, apart
  from the feature settings). Presence, read receipts and who may write stay there too; the settings
  view reads and writes them through the worker.
- Relays: damus, nos.lol, primal, nostr.oxtr.dev (the app's defaults; the manifest's CSP
  allows exactly these, checked by `tests/manifest.test.js`). Connected only while the feature is on.

### Link

1. Open kick.com, click the lock button in the top bar (or bottom left): a QR code shows.
2. Phone: KCIKTV → Chats → Encrypted messages → Devices → **Link a device**, scan it.
