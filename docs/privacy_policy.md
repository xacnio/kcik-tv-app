# Privacy Policy

**Last Updated:** December 30, 2026

## Summary

This policy covers the three KCIKTV products:

- the **Android app** (TV, phones and tablets),
- the **Windows desktop app**,
- the **KCIKTV Chrome extension** for kick.com.

The short version:

- **You have no account with us.** You can sign in with your Kick account, and that sign-in is between you and Kick.
- **We run no servers.** The apps and the extension talk directly to Kick and to the other services listed below. None of them sends your Kick data, messages, settings or files to us.
- **The apps send anonymous usage counts; the extension sends none.** The Android app uses Google Firebase Analytics and the desktop app Google Analytics. The counts contain no Kick username, channel names, chat text or search terms, and you can turn them off in the app's settings. The Chrome extension has no analytics or telemetry of any kind.
- **Secrets are encrypted on your device.** This covers sign-in tokens, messenger keys, proxy passwords and API keys.
- **Encrypted messages are end-to-end encrypted.** They travel through public Nostr relays that we do not run. The relays cannot read them, but some metadata is public (see "Encrypted messages" below).
- We do not sell data, show ads or build profiles.

**Disclaimer:** KCIKTV is an unofficial, independent, open-source project. It is **not affiliated with, authorized by, or endorsed by Kick.com, Blerp, or any other service it connects to**. All trademarks belong to their respective owners and are used for identification only.

## Who is responsible

KCIKTV is made by an independent developer (contact details at the end). "We" in this policy means that developer. When you use KCIKTV you are also using Kick's services directly, and Kick handles that data under the [Kick Privacy Policy](https://kick.com/privacy-policy). The same goes for every other service listed below: each one has its own policy.

## Analytics

### Android app

The Android app uses **Google Firebase Analytics** to see which parts of the app are used. These are the events the app sends:

| Event | Extra data sent with it |
|---|---|
| `app_open` | none |
| `screen_view` | `screen_name`: the app screen opened, one of HOME, BROWSE, CATEGORY_DETAILS, FOLLOWING, CHATS, CHANNEL_PROFILE, STREAM_FEED, CLIP_FEED, COLLECTIBLES, DROPS, REWARDS_HUB |
| `channel_view` | none (not which channel) |
| `vod_view`, `clip_view` | none (not which video) |
| `chat_message_sent` | none (not the message or the channel) |
| `search` | none (not what you searched for) |
| `pip_mode_entered`, `mini_player_used` | none |
| `feature_used` | `feature_name`: a player setting you picked, such as `quality_auto`, `quality_audio_only`, `quality_1080p`, `playback_speed_1.5x` or `catch_up_<mode>` |
| `app_error` | `error_type`: a video player error code, such as `player_error_404` |

These events come from the phone and tablet interface. The TV interface sends none of them.

**What is not sent.** The app never gives Firebase your Kick username, user ID, email, channel names, chat messages, search text, encrypted messages or the contents of anything you watch. It sets no user ID and no user properties. In the app's manifest it turns off:

- advertising ID collection,
- ad personalization signals,
- Firebase's automatic screen reporting.

**What Firebase adds itself.** On every Android device the app runs on, including TV, the Firebase SDK also records its own standard events (such as first open, session start and engagement time). It records basic device information too: device model, Android version, app version, language, and an approximate location such as the country, which Google estimates from the connection. Firebase links these events to a random **app instance ID** that it creates for each installation. This ID does not contain your name or Kick account, but it does let Google group the events from one installation together. Google processes this data under the [Firebase privacy terms](https://firebase.google.com/support/privacy). We see it only as reports in the Firebase console.

**Opting out.** Turn off "Share anonymous usage stats" in Settings › App (phone and tablet) or Settings › General (TV). The app then tells Firebase to stop collecting, including its automatic events. The app shows a one-time notice that the stats are on. Builds made from the source code without a Firebase configuration file send no analytics.

### Desktop app

The desktop app sends usage counts to **Google Analytics** (the GA4 Measurement Protocol). It uses the same event names as the Android app:

| Event | Extra data sent with it |
|---|---|
| `app_open` | none |
| `screen_view` | `screen_name`: the page opened, one of HOME, BROWSE, CATEGORY_DETAILS, SEARCH, CHANNEL_PROFILE, WATCH, VOD, CLIP, FOLLOWING, SETTINGS, LOGIN, REWARDS_HUB, INVENTORY, DROPS, COLLECTIBLES, EVENTS, CHATS, ABOUT |
| `channel_view`, `vod_view`, `clip_view` | none (not which channel or video) |
| `search` | none (not what you searched for) |
| `chat_message_sent` | none (not the message or the channel) |
| `popout_player`, `mini_player_used` | none |
| `feature_used` | `feature_name`: a player setting you picked, such as `quality_1080p`, `quality_audio_only`, `playback_speed_1.5x`, `captions_on` or `translate_on` |

Every request also carries:

- a random **install ID** the app creates once (a random number and the time it was made), so that Google can tell installs apart. It contains nothing about you or your Kick account;
- a **session number** (the time the app started);
- the **app version** and the **operating system name** (for example `windows`).

Google sees the IP address the request comes from, as with any website, and processes the data under the [Google Analytics terms](https://policies.google.com/technologies/partner-sites). Requests go straight to Google, not through the proxy. Events are sent in small batches about once a minute.

**Opting out.** Turn off "Share anonymous usage stats" in Settings › App. Nothing is queued or sent after that. The app shows a one-time Windows notification that the stats are on. Builds made from the source code without the Google Analytics keys send nothing.

The desktop app has no crash reporting: its diagnostic logs (`crash.log`, `hangs.log`) stay on your computer.

### Chrome extension

The Chrome extension contains **no analytics, telemetry, crash reporting or tracking code**.

## Your Kick account

Signing in is optional. Without it you can still watch streams, read chat and browse.

### Android app

You sign in on the app's sign-in screen. On a TV you can instead approve the sign-in QR code the TV shows from a phone that is already signed in. If you type your Kick email and password, they go only to kick.com to sign you in. They are never saved. The app keeps the **session token** Kick gives back, plus some cookies, so you stay signed in. It can keep several accounts so you can switch between them.

### Windows desktop app

You sign in with your email and password (sent to kick.com from an embedded kick.com page, and never saved), Kick's TV sign-in QR code, a kick.com sign-in window, or a token you paste. The app keeps the **session token** Kick gives back. It can keep several accounts.

### Chrome extension

The extension **never reads your Kick cookies, session token or password**. It has no `cookies` permission, and its code does not access `document.cookie`, page storage or any sign-in data. It does make a few requests to kick.com from your browser, and like any request to kick.com these carry the browser's own kick.com sign-in. It uses the answers only for:

- `kick.com/api/v1/user`: the Kick account ID and username you are signed in with, used when you create or import a messenger key.
- `kick.com/api/v2/channels/<name>`: a Kick user's public profile (user ID, username, profile picture and bio), used to find people, show pictures and check the bio code described below.
- `kick.com/emotes/<name>`: Kick's public emote list, for the emote picker.

## Data stored on your device

### Android app

- **Session tokens, saved accounts, Kick and Blerp cookies, the messenger storage key, the push registration token, proxy username and password, and the WireGuard configuration** are encrypted with AES-GCM under a key held in the **Android Keystore**. They are then stored in the app's private preferences.
- **Encrypted messages** (keys, contacts and conversations) live in one file sealed with XChaCha20-Poly1305. Its key is stored as above.
- **Settings, watch progress for past broadcasts and similar preferences** are kept in the app's private storage. Android's built-in WebView keeps kick.com cookies in the app's private storage too.
- **App backup is turned off** (`allowBackup="false"`), so this data is not copied to Google backups.
- **Downloads and screenshots** you make are saved where you choose on your device.

### Windows desktop app

The app keeps its data in `%APPDATA%\KCIKTV`, and cached pictures in `%LOCALAPPDATA%\KCIKTV`.

- **Secrets are sealed in a vault.** Each secret is encrypted with **XChaCha20-Poly1305** under one random 256-bit key. This covers the session token, saved accounts' tokens, each account's messenger storage key, Blerp cookies, the proxy password, the WireGuard configuration and translation API keys.
- **Without the app lock**, Windows **DPAPI** protects that key for your Windows user (`vault.key`).
- **With the app lock on**, the key is no longer stored with Windows. It is only wrapped by your app password (**Argon2id**) or by **Windows Hello**, and the app asks for one of them before it opens.
- **Encrypted messages** for each account are in one file sealed with XChaCha20-Poly1305 (`messenger\<account id>`). Its key is sealed by the vault.
- **Settings, window layout, your list of chats, watch history for past broadcasts, go-live choices and downloaded models** are stored as plain files in the same folder.
- **The embedded browser views** used for Kick sign-in, Kick's bot check and Blerp keep their own cookies in browser profiles inside that folder (`webview`, `webview-blerp`).

### Chrome extension

- **The messenger's state** (this browser's device key, the identity key if you created or imported one here, contacts, conversations and privacy choices) is encrypted with **AES-GCM (256-bit)**. It is stored in `chrome.storage.local`. The key is a **non-extractable** Web Crypto key kept in the extension's IndexedDB: scripts can use it, but cannot read it out. This protects the data at rest, but not against someone who has a full copy of your browser profile.
- **Extension settings** (which features are on and their options) and **recently used emoji** are stored in `chrome.storage.local` without encryption. They contain no personal data.
- **Kick profile picture addresses and the chat windows you have open** are kept in `chrome.storage.session`. They are cleared when the browser closes.

## Encrypted messages

All three products can send end-to-end encrypted private messages between KCIKTV users. The messenger is **off by default** in the apps. In the extension, the messenger module is on by default. Before you link it or create a key there, it only connects to the relays and listens for messages addressed to its own new, random device key. It publishes nothing.

### How it works

- Each user has an **identity key**. Each of their devices (phone, computer, browser) has its own **device key**.
- Messages are encrypted on your device for each of the recipient's devices and each of your own. They use NIP-44 encryption inside NIP-59 "gift wraps" (NIP-17), combined with ML-KEM-768 when the receiving device supports it.
- The encrypted events are sent to public **Nostr relays**. By default these are `relay.damus.io`, `nos.lol`, `relay.primal.net` and `nostr.oxtr.dev`. Third parties run these relays under their own policies. We run none of them.
- Only the devices a message was encrypted for can read it. The relays cannot read message text, see who sent a message, or see your contact list.

### What is public or visible to relays

- **Your directory.** To let others find you, your key-holding device publishes a signed "directory" event (Nostr kind 30078, tagged `kick:<your Kick user ID>` and `kciktv`). Anyone can read it. It contains:
  - your identity public key,
  - your **Kick user ID and Kick username**,
  - up to 8 devices, each with its public key, its post-quantum (ML-KEM) public key, the date it was added and a **device name**,
  - whether people need your message key to write to you (the key itself is never published).

  So anyone can see that a Kick account uses the KCIKTV messenger and how many devices it has. Device names are set automatically and cannot be changed. On **Android** the name is the phone's **manufacturer and model** (for example "Google Pixel 9"). On **Windows** it is "KCIKTV Desktop (Windows)". In the **extension** it is the browser and operating system (for example "Chrome (Windows)").
- **Message events.** Each one shows the recipient device's public key, a one-time sender key, a timestamp moved randomly up to two days into the past, an expiration time and its size.
- **Your connection.** Relays see your IP address and which keys you ask for messages for. Your device keys are listed in your public directory, so a relay could link your IP address to your Kick account. Relays also see which Kick user IDs or identity keys you look up.
- **Presence.** Presence information (whether you are online) is sent in encrypted "ephemeral" events, which relays pass on and, by the Nostr rules, do not store. You can turn off sharing presence and read receipts in the messenger settings.
- **Bio code.** To prove that a key belongs to a Kick account, the apps show you a short code that you can add to your Kick bio. Your Kick bio is public on Kick. The apps read the public Kick profiles of the people you talk to in order to check their codes.

### How long messages stay on relays

Every event carries a NIP-40 expiration time:

| What | Expires after |
|---|---|
| Messages | 21 to 23 days |
| Read receipts and other control messages | 7 to 9 days |
| Device-link transfers (your contacts and recent history sent to a newly linked device) | 1 to 3 days |
| Presence | not stored (ephemeral events) |
| Your directory | no expiration; each new directory replaces the previous one |

Expiration only works on relays that honor NIP-40. We cannot force a relay to delete anything.

On your devices, each conversation keeps at most the latest 2,000 messages.

### Push wake-ups

On Android you can turn on **instant push**. This requires a separate UnifiedPush app such as **ntfy**, which uses `ntfy.sh` unless you set another server. That app gives KCIKTV a push address. KCIKTV sends this address, end-to-end encrypted, to the people you have conversations with who are allowed to write to you. It does this at most once a week, or when the address changes.

When one of them sends you a message, their KCIKTV (Android, Windows or the extension) sends an HTTP POST with the body `1` to your push address. The push server sees:

- the push address,
- the time,
- the IP address of the person waking you.

It sees nothing about the message or who it is from. Turning instant push off tells your contacts to stop.

### Linking devices

You link a computer or browser by showing a code or QR code on it and scanning it with the device that holds your identity key. The code contains the new device's public key, a one-time secret and its device name. Your key-holding device then sends the new device your contacts and recent conversations, encrypted for that device only. You can also export your identity key, protected by a password you choose, and import it on another device.

## Services each product connects to

Each product connects to the services below only to provide the feature described. Each service receives only what your device sends it directly, and your IP address is visible to every service contacted. We pass nothing on to any of them.

### Kick (Android and Windows apps)

The Chrome extension's few kick.com requests are listed in its own section below.

- **Kick's websites and APIs** (`kick.com`, `web.kick.com`, `search.kick.com`, `websockets.kick.com` and Kick's realtime chat server). They are used for browsing, chat, following, rewards, drops, clips, past broadcasts, search, moderation tools and every other Kick feature. When you are signed in, your session token is sent with these requests, as Kick's own apps do.
- **Kick's video and image servers** (for example `files.kick.com`, `images.kick.com`, `stream.kick.com` and the storage Kick points to). They supply streams, thumbnails, profile pictures, badges and emotes. Emotes come only from Kick; no third-party emote services are used.
- **Kick's bot check.** On Android and Windows, some Kick requests are made from a hidden kick.com page inside the app, so that Kick's own bot protection (Kasada) can run. That page is kick.com itself and loads whatever kick.com loads.
- **Watch time.** While you are signed in and watching live, the apps keep Kick's viewer connection open for that channel, as kick.com does. This lets the watch time count toward your Kick level, rewards and drops.
- **Go-live notifications** (Android and Windows, off by default) come from Kick's own realtime feed of the channels you follow. To show a notification, the Windows app fetches the channel's picture and whether you turned on its notification bell on Kick.
- **TV sign-in approval.** When you approve a TV's sign-in by scanning its QR code (Android) or pasting its link (Windows), the code is sent to Kick with your session token.

### Android app

- **Google Firebase Analytics**: see "Analytics".
- **GitHub** (`api.github.com`, `github.com`): checks for new releases. Automatic checks are on by default and can be turned off in settings. Update files are downloaded only when you choose to install.
- **Blerp** (`blerp.com`, `api.blerp.com`, Blerp's CDNs): optional, off by default. Used for Blerp sounds and points on channels that use Blerp. See "Blerp".
- **Nostr relays and push servers**: only if you use encrypted messages; see "Encrypted messages".
- **Link previews.** When you tap a link that leaves the app, a prompt asks before opening it. The prompt can load a preview of that page (title, description and picture). It does this right away for sites you marked as trusted, and otherwise only when you ask. Loading the preview contacts that website.
- **Google Fonts** (`fonts.googleapis.com`, `fonts.gstatic.com`): only when you preview or choose one of the optional fonts.
- **jsDelivr** (`cdn.jsdelivr.net`): the release notes ("What's new") view loads a Markdown library from it.
- **Your own proxy or WireGuard server**: only if you set one up; see "Proxy and WireGuard tunnel".

### Windows desktop app

- **Google Analytics** (`www.google-analytics.com`): anonymous usage counts, unless you turn them off; see "Analytics".
- **GitHub** (`api.github.com`, `github.com`): checks for new releases when the app starts and every 6 hours, unless you turn checks off. Nothing is downloaded or installed unless you choose to update.
- **Blerp**: an optional built-in extension, off until you turn it on in Settings › Extensions. See "Blerp".
- **Nostr relays and push servers**: only if you use encrypted messages.
- **Link previews**: the "open an outside link?" prompt fetches a preview of the page only when you ask for it.
- **Your own proxy or WireGuard server**: only if you set one up.
- **Live captions.** Captions are off by default. Speech recognition runs **entirely on your computer** with local models (Whisper and sherpa-onnx), so no audio leaves your computer. The models are downloaded from **Hugging Face** (`huggingface.co`) only when you press Download in Settings. They are stored in `%APPDATA%\KCIKTV\models` and can be deleted in Settings › Storage.
- **Caption translation.** Translation is off by default and translates only caption sentences, never chat or your messages. When you turn it on, finished caption sentences and the language codes go to the engine you choose:
  - **Local model** (default): runs on your computer. The model is downloaded from Hugging Face when you choose it. Nothing else is sent.
  - **OpenAI-compatible server**: sent to the address you enter, with your API key if you give one. The default address is `http://localhost:11434/v1`, a server on your own computer such as Ollama. If you enter OpenAI, OpenRouter or another online service, the text goes to that service.
  - **DeepL**: sent to DeepL's API (`api.deepl.com` or `api-free.deepl.com`) with your DeepL API key.
  - **Google**: sent to the Google Cloud Translation API with your API key. Without a key, it is sent to Google's free translation address (`clients5.google.com`).

  API keys are sealed in the vault.
- **Discord Rich Presence** (off by default). When you turn it on, the app tells the Discord app running on your computer what you are doing, over Discord's local connection. That is the stream you are watching (channel name, title, category, viewer count and picture), the video or clip with its link, or which page of the app you are on. Discord then shows this on your Discord profile according to your Discord settings.
- **Third-party desktop extensions.** You can add web extensions made by others by placing their folders in the extensions folder. Each one is off until you turn it on, and Settings shows the services it says it talks to. Such extensions run in their own browser profile, never receive your Kick session, cookies or token, and can only see your Kick username if they ask for it. What they do with data is up to their authors, not this policy.

### Chrome extension

- **kick.com and files.kick.com**: the public profile, emote and account lookups described under "Your Kick account" above, plus Kick profile pictures and emote images.
- **Nostr relays** (`wss://relay.damus.io`, `wss://nos.lol`, `wss://relay.primal.net`, `wss://nostr.oxtr.dev`): while the messenger module is on.
- **Your contacts' push servers** (most often `ntfy.sh`): the wake-up POST described above, only to people who allowed it and are allowed to write to you.

The extension contacts nothing else. It has no analytics, ads or remote code.

## Blerp

Blerp is an optional, independent service for sound alerts and channel points on some Kick channels. It is off by default in the Android app and the Windows app, and the extension does not use it. If you turn it on:

- **Signing in.** You sign in on Blerp's own page. To make Blerp's "Log in with Kick" work without a form, the app puts your Kick session into the Blerp window as kick.com cookies. Blerp then receives whatever Kick's sign-in grants it. You can also sign in with the other options Blerp offers, such as Google, Apple or Twitch.
- **Your Blerp session.** The app keeps your Blerp session cookies encrypted on your device and sends them with Blerp requests.
- **What Blerp receives.** Blerp gets the Kick channel you are watching (to find its soundboard), your sound searches, the sounds you save or play, and the points you earn or spend.

See the [Blerp Privacy Policy](https://blerp.com/privacy-policy).

## Proxy and WireGuard tunnel

The Android and desktop apps can send their Kick requests through a proxy that you set up yourself, for example on a network that only allows connections through a proxy. It is off unless you configure it.

- **Proxy types.** It can be a SOCKS5 or HTTP proxy, or a **WireGuard** configuration file that you import. The app runs WireGuard **inside the app only**, with no system VPN, network adapter or administrator rights.
- **What goes through it.** Only requests to Kick's API (`kick.com`, `web.kick.com`, `search.kick.com`) can go through it. By default that is the channel, video and stream requests, plus requests that fail on a direct connection; you can choose to send all of them. Everything else connects directly.
- **Who can see it.** Whoever runs that server can see which Kick addresses you contact and when. The contents stay protected by HTTPS.
- **Your credentials.** Proxy passwords and WireGuard configurations, which contain a private key, are stored encrypted on your device and go to nobody but that server.

## Chrome extension: data use and permissions

This section describes the Chrome extension on its own.

### What user data it handles

- **Personal communications.** It handles the encrypted messages you send and receive, and your contacts. They are encrypted on your device and sent only to the Nostr relays listed above, which cannot read them. They are stored only in your browser, encrypted.
- **Kick account information.** It reads your Kick user ID and username from kick.com, and the public Kick profiles (user ID, username, picture, bio) of people you look up or talk to. These are used to find contacts, show names and pictures, and check bio codes. Your Kick user ID and username are published in your messenger directory when you create a key or link this browser (see "What is public or visible to relays" above).
- **Website content.** On kick.com, the extension's scripts read only:
  - the address of the page you are on, to know which channel or profile is open,
  - the profile links in Kick's user cards,

  so that they can place the messenger buttons. They do not read chat, cookies, page storage or what you type into kick.com. The messenger windows are extension pages framed into kick.com, so kick.com's scripts cannot read them or what you type in them.
- **Notifications.** For a new message, the extension shows a Chrome notification with the sender's Kick name, their picture and the first 180 characters of the message. For a message request it shows only the name. Notifications are created locally and can be turned off in the extension's settings.

### How it is shared

The data goes only to kick.com, the Nostr relays and push servers, as described above. It is never sold, never used for advertising or creditworthiness, and never sent to us. No one reads your messages but the devices they are encrypted for.

### Permissions

| Permission | Why it is needed |
|---|---|
| `storage` | To keep the extension's settings and its encrypted messenger state on your computer. |
| `notifications` | To tell you about new messages and message requests. |
| `alarms` | To wake the extension's background worker once a minute while the messenger is on, so it can reconnect to the relays and fetch new messages. |
| `declarativeNetRequestWithHostAccess` | For one rule that removes the `Origin` header from the extension's own background requests to `ntfy.sh`. ntfy.sh refuses browser requests that carry this header, and these are the push wake-ups. The rule does not touch your tabs or any other website. |
| Host access to `https://kick.com/*` | To run the messenger's buttons and windows on kick.com, and to look up Kick profiles, your Kick account and emotes. |
| Host access to `https://files.kick.com/*` | To load Kick profile pictures and emotes, for example for notification icons. |
| Host access to `https://ntfy.sh/*` | To send push wake-ups to contacts who use ntfy.sh, and for the header rule above. |

The extension runs content scripts only on `https://kick.com/*`. The one that runs in the page itself only answers the extension's requests for a channel's public profile or emote list.

## Android app permissions

The Android app requests these permissions:

- **Internet (`INTERNET`):** Required to load streams, chat and data from Kick and the other services listed above.
- **Network state (`ACCESS_NETWORK_STATE`):** Used to check whether you are online and what kind of connection you have, to choose video quality and to reconnect chat and messages.
- **Camera (`CAMERA`):** Used to scan QR codes. These are a TV's sign-in code, or a device link code or exported key for encrypted messages. The camera is used only while the scanner is open, and no images are stored.
- **Query packages (`QUERY_ALL_PACKAGES`):** Used to see installed browsers and apps, so that links (for example YouTube or X) open in their own apps. It is also used to find UnifiedPush apps such as ntfy.
- **Install packages (`REQUEST_INSTALL_PACKAGES`):** Used for the in-app update feature.
- **Foreground service (`FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `FOREGROUND_SERVICE_REMOTE_MESSAGING`, `FOREGROUND_SERVICE_DATA_SYNC`):** Required for background audio playback, for keeping chats and encrypted messages connected in the background when you turn that on, and for finishing downloads.
- **Ignore battery optimizations (`REQUEST_IGNORE_BATTERY_OPTIMIZATIONS`):** Used only when you ask, so that background chats and messages are not cut off by battery saving.
- **Notifications (`POST_NOTIFICATIONS`):** Used for playback controls, update alerts, chat notifications, go-live alerts and new messages.
- **Wake lock (`WAKE_LOCK`):** Keeps the screen on while you watch, and keeps background playback and connections running.
- **Vibration (`VIBRATE`):** Haptic feedback for interactions.
- **Storage (`WRITE_EXTERNAL_STORAGE`, Android 9 and older only):** Used to save downloaded videos, clips and screenshots.

## Data deletion

We do not hold your data on any server, so there is nothing for us to delete. You control everything stored on your devices.

### Android app

- **Logging out** ends your session on kick.com, deletes that account's token and cookies from the app, and switches to another saved account if there is one.
- **Turning encrypted messages off** stops them but keeps your keys and conversations for later.
- **Deleting everything.** Clearing the app's storage in Android settings, or uninstalling the app, deletes everything the app stored, including messenger keys and conversations.

### Windows desktop app

- **Signing out** deletes that account's token and clears the embedded browser's cookies.
- **Turning encrypted messages off** for an account keeps its keys and conversations for later.
- **Resetting the vault** (offered on the app lock screen) makes all sealed data permanently unreadable. That includes tokens, messenger storage keys and API keys.
- **Clearing cache** in Settings deletes cached pictures. Settings › Storage deletes downloaded models.
- **Deleting everything.** The app has no installer. To remove everything, delete the program folder and the `%APPDATA%\KCIKTV` and `%LOCALAPPDATA%\KCIKTV` folders. If you used the Windows Hello app lock, turning the lock off first also removes KCIKTV's Windows Hello key.

### Chrome extension

- **Unlinking** (in the messenger panel) deletes everything the messenger stored in this browser and starts over with a new device key. If this browser holds your identity key, export it first or it will be lost.
- **Turning the messenger module off** disconnects it from the relays but keeps its data.
- **Removing the extension** from Chrome deletes all its stored data.

### Data on Nostr relays and push servers

- **Messages and other events** expire as shown in "How long messages stay on relays" above, on relays that honor expiration.
- **Removing a device.** From the device that holds your identity key, you can remove a linked device from your directory. A new directory without it is published, and that device gets no new messages.
- **Your directory itself** cannot be deleted by KCIKTV. The apps do not send deletion requests, so your last published directory may stay on the relays for as long as each relay keeps it.
- **Push wake-ups** are handled by the push service you chose, under its own policy.

### Analytics data

Analytics data is held by Google (Firebase for Android, Google Analytics for the desktop app) under its own retention rules. Because the apps send no account or personal identifiers, we cannot find or delete the data of a specific person.

## Children's Privacy

Our Service does not address anyone under the age of 13. We do not knowingly collect personally identifiable information from anyone under the age of 13.

## Changes to This Policy

We may update this Privacy Policy from time to time, so please review this page periodically. Changes take effect when the new version is posted on this page, and the "Last Updated" date at the top shows when that was.

## Contact Us

If you have any questions or suggestions about our Privacy Policy, do not hesitate to contact us via our [GitHub Repository](https://github.com/xacnio/kcik-tv-app) or email us at me@xacnio.dev
