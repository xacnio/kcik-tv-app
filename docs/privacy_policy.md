# Privacy Policy

**Last updated:** December 31, 2026

This policy covers the three KCIKTV products: the **Android app** (phones, tablets and Android TV), the **desktop app** and the **Chrome extension** for kick.com.

## In short

- **You have no account with us and we run no servers.** The apps and the extension talk directly to Kick and the other services listed below. None of them sends your Kick data, messages, settings or files to us.
- **The apps send anonymous usage counts, which you can turn off.** They contain no Kick username, channel names, chat text or search terms. The Chrome extension sends none.
- **Secrets are encrypted on your device:** sign-in tokens, messenger keys, proxy passwords and API keys.
- **Private messages are end-to-end encrypted.** They travel through public Nostr relays that cannot read them.
- We do not sell data, show ads or build profiles.

KCIKTV is an unofficial, open-source project made by an independent developer ("we"). It is **not affiliated with, authorized by or endorsed by Kick.com, Blerp or any other service it connects to**. When you use KCIKTV you also use those services directly, under their own policies, such as the [Kick Privacy Policy](https://kick.com/privacy-policy).

## Analytics

**Android app.** Uses Google Firebase Analytics. The app sends these events: `app_open`, `screen_view` (which app screen, such as HOME or BROWSE), `channel_view`, `vod_view`, `clip_view`, `chat_message_sent`, `search`, `pip_mode_entered`, `mini_player_used`, `feature_used` (a player setting, such as `quality_1080p`) and `app_error` (a player error code). None of them says which channel, video, message or search it was about. The TV interface sends none of these events.

The app sets no user ID and no user properties, and it turns off advertising ID collection, ad personalization and automatic screen reporting. The Firebase SDK still adds its own standard events (first open, session start, engagement time), basic device information (model, Android version, app version, language, approximate country) and a random **app instance ID** for each installation. Google processes this under the [Firebase privacy terms](https://firebase.google.com/support/privacy).

**Desktop app.** Sends the same kind of events to Google Analytics (GA4 Measurement Protocol), directly and never through a proxy. Each request carries a random **install ID**, the session start time, the app version and the operating system name. Google sees the IP address of the request ([Google's terms](https://policies.google.com/technologies/partner-sites)). There is no crash reporting: diagnostic logs stay on your computer.

**Turning it off.** Turn off "Share anonymous usage stats" in the app's settings. Nothing is collected or sent after that. Both apps tell you once that the stats are on. Builds made from the source code without the analytics keys send nothing.

**Chrome extension.** No analytics, telemetry, crash reporting or tracking of any kind.

## Your Kick account

Signing in is optional; you can watch, read chat and browse without it.

- **Apps.** If you type your Kick email and password, they go only to kick.com and are never saved. You can also sign in with a QR code, a kick.com sign-in window or (desktop) a pasted token. The app keeps the **session token** Kick returns, plus some cookies on Android, so you stay signed in. Several accounts can be saved.
- **Chrome extension.** It **never reads your Kick cookies, session token or password**, and has no `cookies` permission. It makes three kinds of requests to kick.com, which carry the browser's own kick.com sign-in like any request there: your account ID and username (`/api/v1/user`, used when you create or import a messenger key), public profiles (`/api/v2/channels/<name>`: ID, username, picture and bio) and Kick's public emote list.

## Data stored on your device

- **Android.** Tokens, saved accounts, cookies, the messenger storage key, the push address, proxy credentials and the WireGuard configuration are encrypted with AES-GCM under a key held in the **Android Keystore**. Messenger data is one file sealed with XChaCha20-Poly1305. Settings and watch progress stay in the app's private storage. App backup is off, so nothing is copied to Google backups.
- **Desktop.** Data is kept in the app's folder in your user profile (on Windows, `%APPDATA%\KCIKTV`, with cached pictures in `%LOCALAPPDATA%\KCIKTV`). Every secret (tokens, messenger keys, Blerp cookies, proxy password, WireGuard configuration, translation API keys) is sealed with **XChaCha20-Poly1305** under one random key. That key is protected by the operating system (Windows DPAPI, the macOS Keychain or the Linux Secret Service; without a keyring, a file only your user can read). With the **app lock** on, it is wrapped only by your app password (Argon2id) or Windows Hello / Touch ID instead. Settings, layout, your chat list and watch history are plain files. The built-in browser views (Kick sign-in, Kick's bot check, Blerp) keep their own cookies in that folder.
- **Chrome extension.** The messenger's state is encrypted with AES-GCM (256-bit) in `chrome.storage.local`, under a **non-extractable** Web Crypto key in the extension's IndexedDB. Settings and recent emoji are stored unencrypted and contain no personal data. Profile picture addresses and open chat windows are kept in `chrome.storage.session` and cleared when the browser closes.

## Encrypted messages

All three products can send end-to-end encrypted private messages between KCIKTV users. The messenger is off by default in the apps. In the extension it is on, but until you create or link a key it only listens for messages to its own random device key and publishes nothing.

**How it works.** Each user has an identity key and each device its own device key. Messages are encrypted on your device for each receiving device (NIP-44 inside NIP-59 gift wraps, plus ML-KEM-768 where supported) and sent through public **Nostr relays**: by default `relay.damus.io`, `nos.lol`, `relay.primal.net` and `nostr.oxtr.dev`. Third parties run them; we run none. Relays cannot read the text, the sender or your contact list.

**What is public.**

- **Your directory**, so others can find you: your identity public key, **Kick user ID and username**, up to 8 devices (public keys, date added and an automatic device name such as "Google Pixel 9", "KCIKTV Desktop (Windows)" or "Chrome (Windows)") and whether people need your message key to write to you. Anyone can see that a Kick account uses the messenger.
- **Message events** show the receiving device's key, a one-time sender key, a time shifted randomly up to two days back, an expiry and the size.
- **Relays see your IP address** and the keys you fetch messages for, so a relay could link your IP address to your Kick account.
- **Presence** travels in encrypted ephemeral events that relays do not store. You can turn off presence and read receipts.
- **Bio code.** To prove a key is yours you can add a short code to your public Kick bio. The apps read the public profiles of the people you talk to in order to check theirs.

**How long it stays.** Events carry a NIP-40 expiry: messages 21–23 days, receipts and control messages 7–9 days, device-link transfers 1–3 days. Your directory has none; each new one replaces the last. Only relays that honor NIP-40 delete on time; we cannot force a relay to delete anything. Each conversation keeps at most 2,000 messages on your devices.

**Push wake-ups (Android).** If you turn on instant push with a UnifiedPush app such as ntfy (`ntfy.sh` by default), your push address is sent, encrypted, to the contacts allowed to write to you, at most once a week. When they message you, their KCIKTV sends a POST with the body `1` to it. The push server sees the address, the time and the sender's IP address, nothing about the message.

**Linking devices.** A new device shows a code or QR code (its public key, a one-time secret and its name). Your key-holding device scans it and sends your contacts and recent conversations, encrypted for that device only. You can also export your identity key under a password you choose.

## Services each product connects to

Each service receives only what your device sends it for the feature you use, and sees your IP address. We pass nothing on to any of them.

**Both apps**

- **Kick** (`kick.com`, `web.kick.com`, `search.kick.com`, `websockets.kick.com`, Kick's chat, video and image servers) for every Kick feature, with your session token when you are signed in, as Kick's own apps do. Some requests run in a hidden kick.com page so Kick's bot protection (Kasada) can work. While you watch live signed in, the app keeps Kick's viewer connection open so watch time counts toward levels, rewards and drops. Go-live alerts (off by default) use Kick's own feed. Emotes come only from Kick.
- **Google Analytics / Firebase**, unless you turn it off (see "Analytics").
- **GitHub** (`api.github.com`, `github.com`) to check for updates; checks can be turned off and nothing is installed unless you choose to.
- **Link previews**: the prompt before opening an outside link can load a preview of that page, only when you ask (on Android also right away for sites you marked as trusted).
- **Blerp**, **Nostr relays and push servers**, and **your own proxy or WireGuard server**, only if you turn those features on.

**Android only:** Google Fonts when you pick an optional font, and jsDelivr for the release notes view.

**Desktop only**

- **Live captions** (off by default) run speech recognition **entirely on your computer**. The models (Whisper, sherpa-onnx) are downloaded from Hugging Face only when you press Download.
- **Caption translation** (off by default) sends finished caption sentences, never chat or messages, to the engine you choose: a local model (default, nothing sent), an OpenAI-compatible server at the address you enter (default `localhost`), DeepL with your key, or Google (with your key, or Google's free endpoint without one). API keys are sealed in the vault.
- **Discord Rich Presence** (off by default) tells the Discord app on your computer what you are watching or which page you are on.
- **Third-party desktop extensions** you install yourself are off until you enable them, run in their own browser profile and never get your Kick session, cookies or token. What they do with data is up to their authors.

**Chrome extension:** kick.com and files.kick.com (the lookups above, pictures and emotes), the Nostr relays while the messenger is on, and your contacts' push servers (usually `ntfy.sh`). Nothing else; no ads and no remote code.

## Blerp

[Blerp](https://blerp.com/privacy-policy) is an optional, independent service for sound alerts and channel points, off by default in both apps and not used by the extension. If you turn it on, you sign in on Blerp's page; for "Log in with Kick" the app passes your Kick session to the Blerp window as kick.com cookies. Your Blerp session is kept encrypted on your device. Blerp receives the channel you watch, your sound searches, the sounds you save or play and the points you earn or spend.

## Proxy and WireGuard

Both apps can send their Kick API requests through a SOCKS5 or HTTP proxy, or a WireGuard configuration you import, for networks that only allow connections that way. It is off unless you set it up, runs inside the app only (no system VPN or admin rights), and covers only `kick.com`, `web.kick.com` and `search.kick.com`. Whoever runs that server can see which Kick addresses you contact and when; the contents stay protected by HTTPS. Your credentials go to nobody but that server.

## Chrome extension: data use and permissions

- **Personal communications:** your encrypted messages and contacts, stored only in your browser, encrypted, and sent only to the Nostr relays, which cannot read them.
- **Kick account information:** your Kick user ID and username, and the public profiles of people you look up or talk to. Your ID and username are published in your messenger directory once you create a key or link the browser.
- **Website content:** on kick.com the scripts read only the page address and the profile links in Kick's user cards, to place the messenger buttons. They do not read chat, cookies, page storage or what you type into kick.com. The messenger windows are extension pages that kick.com's scripts cannot read.
- **Notifications** show the sender's name, picture and the first 180 characters of a new message (only the name for a request). They are created locally and can be turned off.

This data goes only to kick.com, the relays and push servers. It is never sold, never used for advertising or credit decisions, and never sent to us.

| Permission | Why |
|---|---|
| `storage` | Settings and the encrypted messenger state on your computer. |
| `notifications` | New messages and message requests. |
| `alarms` | Waking the background worker once a minute while the messenger is on, to reconnect and fetch messages. |
| `declarativeNetRequestWithHostAccess` | One rule that removes the `Origin` header from the extension's own push requests to `ntfy.sh`, which refuses them otherwise. It touches no tab or other site. |
| `https://kick.com/*` | The messenger's buttons and windows on kick.com, and profile, account and emote lookups. |
| `https://files.kick.com/*` | Profile pictures and emotes. |
| `https://ntfy.sh/*` | Push wake-ups to contacts who use ntfy.sh. |

## Android permissions

- **Internet and network state:** loading streams and chat, choosing video quality, reconnecting.
- **Camera:** scanning QR codes (TV sign-in, device links, exported keys) while the scanner is open; no images are stored.
- **Query packages:** opening links in their own apps and finding UnifiedPush apps.
- **Install packages:** in-app updates.
- **Foreground service, wake lock and ignore battery optimizations** (the last only when you ask): background audio, background chats and messages, finishing downloads, keeping the screen on while you watch.
- **Notifications:** playback controls, updates, chat, go-live alerts and messages.
- **Vibration:** haptic feedback. **Storage** (Android 9 and older): saving downloads and screenshots.

## Deleting your data

We hold nothing on any server, so there is nothing for us to delete.

- **Signing out** removes that account's token and cookies from the app.
- **Turning the messenger off** keeps your keys and conversations for later. In the extension, **Unlinking** deletes everything the messenger stored there (export your identity key first if this browser holds it).
- **Everything at once:** uninstall the Android app or clear its storage; delete the desktop app and its data folders (resetting the vault from the lock screen makes all sealed data unreadable); remove the extension from Chrome.
- **On relays,** events expire as described above. Removing a device publishes a directory without it. KCIKTV cannot delete your last directory from relays.
- **Analytics** data is held by Google under its own retention rules. Since no personal identifiers are sent, we cannot find one person's data.

## Children

KCIKTV is not meant for anyone under 13, and we do not knowingly collect information from them.

## Changes

We may update this policy. Changes take effect when posted here, and the date at the top shows the latest version.

## Contact

Questions: open an issue on [GitHub](https://github.com/xacnio/kcik-tv-app) or email me@xacnio.dev. See also the [Terms of Use](../terms/).
