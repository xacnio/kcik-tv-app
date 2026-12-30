# KCIKTV extensions

Extensions add a feature to the watch page: a button in the chat header, the panel that button opens, and
optional work in the background while a channel plays. Each one is listed in **Settings › Extensions** with
its author, version and permissions. **Every extension is off until the user turns it on there.**

There are two kinds, and they share one model:

| | Native | Web |
|---|---|---|
| Written in | Rust, inside the app (`src/system/ext/<id>/`) | HTML/CSS/JS, in a folder |
| Shipped | built in, reviewed like the rest of the app | the user drops the folder into the extensions folder |
| Panel | drawn with GPUI, like the app itself | the extension's own page in a WebView2 popup |
| Reaches | anything the app passes it (`ChannelCtx`, `rt::api()`, …) | only the `window.kciktv` bridge |
| Example | `blerp/` | `apps/desktop/extensions-sample/hello/` |

---

## Web extensions

### Where they live

```
%APPDATA%\KCIKTV\extensions\<id>\           the folder you ship
    manifest.json
    index.html (and any other files)
%APPDATA%\KCIKTV\extensions-data\<id>\      made by the app: browser profile + storage.json
```

**Settings › Extensions › Open folder** opens the first folder. After you add or change one, press
**Scan again** (or restart the app). The folder name does not matter; the `id` in the manifest does.

### manifest.json

```json
{
  "id": "hello",
  "name": "Hello",
  "version": "1.0.0",
  "author": "you",
  "description": "One line shown in Settings.",
  "homepage": "https://example.com",
  "icon": "icon.svg",
  "panel": { "entry": "index.html", "width": 380, "height": 560 },
  "permissions": ["identity", "network:api.example.com"]
}
```

| Key | Required | Notes |
|---|---|---|
| `id` | yes | `a-z 0-9 - _ .`, up to 64 characters, not starting with `.`. It must be unique: a folder whose id is taken (by a built-in extension or another folder) is skipped. |
| `name` | yes | Shown in Settings and as the button's tooltip. |
| `version`, `author`, `description`, `homepage` | no | Shown in Settings. `homepage` (http/https) opens after the user confirms the link. |
| `icon` | no | A file in the folder (SVG or PNG), drawn at 16 px on the button. Without one, a puzzle piece is shown. |
| `panel.entry` | no | The page the panel opens (default `index.html`). |
| `panel.width`, `panel.height` | no | Logical pixels, 240–900 (default 380 × 560). |
| `permissions` | no | See below. Unknown keys anywhere in the file are ignored. |

### Permissions

| Permission | What it gives |
|---|---|
| `identity` | `kciktv.context.viewer` is the viewer's Kick username (otherwise `null`). |
| `network:<host>` | Nothing technically: it tells the user, in Settings, which services the page talks to. Declare every host you `fetch`. |

A web extension **never** gets the Kick session, its cookies or its token, nor any other extension's data:
its page runs in a browser profile of its own and is served from `http://kext.localhost/`, not from kick.com.

### The page

The page is served from your folder at `http://kext.localhost/<path>`. Relative links work as on any site;
a request that leaves the folder (`../`) is refused. Use the dark theme (`kciktv.context.theme` is `"dark"`):
the popup has a dark frame with rounded corners. When the user clicks elsewhere, the popup hides; your page
keeps running for 10 minutes so that opening it again is instant, then it is closed.

### `window.kciktv`

Injected before your scripts run. Every method returns a Promise.

```js
kciktv.version            // 1
kciktv.context            // { channel: { slug, id }, viewer: "name" | null, language: "tr", theme: "dark" }

kciktv.on("context", ctx => …)   // the user switched channel while your page was open (or hidden)
kciktv.on("show", ctx => …)      // the popup was opened again
kciktv.off(name, callback)       // or call the function `on` returned

await kciktv.storage.set("key", value)  // any JSON value; 1 MB in all, per extension
await kciktv.storage.get("key")         // the value, or null
await kciktv.storage.remove("key")
await kciktv.storage.keys()             // ["key", …]

await kciktv.setBadge("3")       // a short text on the button (null clears it); kept until changed
await kciktv.openUrl("https://…") // the app asks the user before opening it in their browser
await kciktv.close()             // hides the popup
```

`channel.id` is `0` until the channel has loaded; listen for `context` to get the real one.

### Try it

Copy `apps/desktop/extensions-sample/hello` into the extensions folder, press **Scan again**, turn **Hello**
on, open a channel and click its button in the chat header. In a debug build, right-click the page and pick
**Inspect** for the developer tools.

---

## Native extensions

A native extension is a module in `src/system/ext/` that implements `ext::Extension`:

```rust
pub trait Extension: Send + Sync {
    /// Who made it and what it may use (Settings shows this before it is turned on).
    fn manifest(&self) -> &Manifest;
    /// Called when a channel is opened with the extension on: what it adds there (`None`: nothing).
    fn attach(&self, ctx: &ChannelCtx, cx: &mut App) -> Option<Attached>;
    /// Rows under its card in Settings while it is on (a status, a sign-out button…).
    fn settings(&self) -> Vec<Setting> { Vec::new() }
    /// Forgets what it saved (the app is locked or the account removed).
    fn reset(&self) {}
}
```

- `ChannelCtx` holds the channel's `slug` and `shared` (`channel_id`, `watching`: whether the stream is
  playing in front of the user). Both change while the page is open: read them when you need them.
- `Attached` is what the channel page keeps while it is open:
  - `button`: called on every frame to draw the chat-header button (`ButtonState { tip, badge, lit }`;
    `None` hides it).
  - `opener`: `Opener::View(view)` to show a GPUI view in a popover under the button, or `Opener::Web(..)`.
  Background work belongs to an `Entity` you create in `attach` (see `blerp/channel.rs`): it lives exactly as
  long as the channel page, and dropping it stops your tasks.
- Register it in `ext::native()` in `mod.rs`.

### Rules for every extension

1. **Off by default.** Never turn yourself on, never do work while off (`attach` is not called then).
2. **Ask before spending.** An extension may spend a currency only for an action the user takes in its panel,
   one click per spend, and must say what it costs on that button. Declare it (`Permission::Currency`).
   Nothing in this repository may spend money or paid currencies (Blerp's Beets or Bits, Kick's KICKs).
3. **No Kick session for third parties.** Only a native extension may send the Kick session to its own service,
   and only to link an account the user asked to link (`Permission::KickSession`).
4. **Secrets are encrypted.** Use the app's vault (`crate::account::vault`) for tokens and cookies, never plain files.
5. **Links go through the app.** Open URLs with `link_prompt::ask` (web pages: `kciktv.openUrl`).
6. **Strings are translated.** Add every text to all six `i18n/desktop.*.json` files.
