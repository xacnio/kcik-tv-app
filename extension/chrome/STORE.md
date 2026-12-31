# Chrome Web Store listing

The text for the store's forms, kept next to the code so it stays true to it. Update it when a
permission or a feature changes.

## Store listing

**Name:** KCIKTV

**Summary** (132 characters max, same as the manifest description):

> Unofficial, not affiliated with Kick. Extra features for kick.com, starting with end-to-end encrypted messages.

**Category:** Social & Communication

**Language:** English (the extension also ships Turkish)

**Description:**

```
KCIKTV adds features to kick.com. Each feature is a module with its own switch and settings; one
switch pauses them all. Settings are in the toolbar popup and in a menu on kick.com.

The first module: end-to-end encrypted messages between KCIKTV users.
- Write to other KCIKTV users from kick.com: from a channel, a chat user card or the panel.
- The browser is a linked device of your account in the KCIKTV Android app. The phone keeps the
  identity key; the browser gets its own device key, your contacts and your history.
- Messages are encrypted on your device (NIP-44, wrapped per NIP-59, with post-quantum ML-KEM-768
  next to X25519; each device renews its keys every week) and travel through public Nostr relays,
  which cannot read them. There is no KCIKTV server and no account with us.
- Presence, read receipts and who may write to you are your choice.

More modules for chat, the player and the interface will come as separate switches.

KCIKTV is open source: https://github.com/xacnio/kcik-tv-app
It is an independent project, not affiliated with, authorized or endorsed by Kick. There are no
ads and no analytics in the extension.
```

**Store icon** (128x128, the logo at 96x96 with 16 px of transparent padding): `store-icon-128.png`

**Screenshots** (1280x800, made with made-up users): `screenshot-1-messenger.png` (the panel and a
chat window), `screenshot-2-popup.png` (the settings), `screenshot-3-link.png` (linking the phone).

**Small promo tile** (440x280): `promo-small-440x280.png`. **Marquee** (1400x560):
`promo-marquee-1400x560.png`.

The images are in `artifacts/chrome-store/` (not in git).

**Homepage URL:** https://kcik-tv.xacnio.dev/

**Support URL:** https://github.com/xacnio/kcik-tv-app/issues

## Privacy practices

**Single purpose:**

```
Adds optional features to kick.com. Today that is end-to-end encrypted messaging between KCIKTV
users, shown on kick.com and in the toolbar popup.
```

**Permission justifications:**

| Permission | Justification |
| --- | --- |
| `storage` | Keeps the feature settings and the messenger's state (keys, contacts, history), sealed with a non-extractable AES-GCM key, on this device. |
| `notifications` | Shows a notification for a new message or chat request when its chat isn't open. The user can turn this off in the messenger's settings. |
| `alarms` | Wakes the service worker now and then so it reconnects to the relays and fetches messages that arrived meanwhile. |
| `declarativeNetRequestWithHostAccess` | One session rule removes the Origin header from the extension's own requests to ntfy.sh (tab ID -1 only). ntfy.sh rejects POSTs that carry a browser Origin; the request wakes the recipient's phone so it fetches a new message. No page or tab request is modified. |
| Host `https://kick.com/*` | The content scripts add the messenger's buttons and panel to kick.com; the worker looks up Kick users (name, ID, profile picture) for the chats. |
| Host `https://files.kick.com/*` | Kick emote and profile images shown in the chats and notifications. |
| Host `https://ntfy.sh/*` | The phone wake-up above (the recipient's push endpoint, usually on ntfy.sh). |

**Remote code:** No. All code is in the package; `script-src 'self'`.

**Data usage** (what to tick):

- Personally identifiable information: **yes**. The Kick username and user ID of the user and their
  contacts, to address messages. The user's messenger directory (Kick account to messenger keys)
  is published to the relays so other KCIKTV users can write to them.
- Personal communications: **yes**. The messages, encrypted end to end before they leave the
  device.
- Website content: **yes**. The extension reads which kick.com page and channel is open to show
  the right buttons. It does not collect or send page content.
- Authentication information, health, financial, location, web history, user activity: **no**.
  The extension has no `cookies` permission and does not read or store the Kick session; requests
  to kick.com go through the browser with the user's own session.

Certify all three: not sold to third parties, not used or transferred for purposes unrelated to the
single purpose, not used to determine creditworthiness or for lending.

**Privacy policy URL:** https://kcik-tv.xacnio.dev/privacy/

## Test instructions (for the reviewer)

```
1. Open https://kick.com. The toolbar popup lists the features; the master switch pauses them.
2. On kick.com, the lock button in the top bar opens the messenger panel. Unlinked, it shows a
   QR code: messaging needs the KCIKTV Android app (APK in the GitHub releases), which links this
   browser as a device of the user's account (Chats > Encrypted messages > Devices > Link a device).
3. After linking, a "Encrypted message" button appears by Follow on channel pages and on chat user
   cards; the panel lists the conversations.
No account with us is needed. The extension doesn't need a Kick login to open, but Kick user
lookups work best while signed in to kick.com.
```
