# KCIKTV

An unofficial Kick.com client for **Windows**, **macOS**, **Linux**, **Android** (phone, tablet) and **Android TV**, plus a Chrome extension.
The apps share one Rust core for the Kick API, chat and sessions.

[![Build and Release](https://github.com/xacnio/kcik-tv-app/actions/workflows/release.yml/badge.svg)](https://github.com/xacnio/kcik-tv-app/actions/workflows/release.yml)
[![Website](https://img.shields.io/badge/Website-KCIKTV-53FC18)](https://xacnio.github.io/kcik-tv-app/)

## Disclaimer

KCIKTV is an independent project. It is **not affiliated with, authorized by or endorsed by Kick.com, Blerp, or any other service it connects to**. All trademarks belong to their owners and are used only to identify those services.

The app hosts no content. It is a client for endpoints that anyone can reach. It comes "as is", without warranty. You are responsible for following each platform's Terms of Service.

Features, screenshots and downloads are on **[xacnio.github.io/kcik-tv-app](https://xacnio.github.io/kcik-tv-app/)**.

## Apps

| App | Path | Stack |
| --- | --- | --- |
| Desktop (Windows, macOS, Linux) | `apps/desktop` | Rust, GPUI. The player is FFmpeg-free: HLS goes through `kciktv-hls` and is decoded through telecine (on the GPU with D3D11 on Windows). |
| Android / Android TV | `android/` | Kotlin. Uses the Amazon IVS player. Calls the Rust core through UniFFI. |
| Chrome extension | `extension/chrome` | Adds features to kick.com through a module system. The first module is end-to-end encrypted messaging, as a linked device of the app. |
| Website | `docs/` | Landing page built with Vite and Tailwind. |

## Repository layout

```
crates/
  kciktv-core        Kick API, chat (Pusher), sessions, shared models
  kciktv-mobile      UniFFI bindings of the core for Android
  kciktv-hls         IVS low-latency HLS reader, DVR and VOD
  kciktv-player      playback (telecine demux and decode; D3D11 and WASAPI on Windows)
  kciktv-frames      CPU frame hand-off between decoder and renderer
  kciktv-captions    live captions helper (Whisper + Silero VAD)
  kciktv-translate   local caption translation helper (llama.cpp)
  kciktv-messenger   E2E direct messages over Nostr (NIP-17/44/59)
  kciktv-tunnel      app-only WireGuard as a local SOCKS5 proxy
apps/desktop         GPUI desktop app (binary: kciktv)
android/             Android app (mobile + TV) and the Pine hook library
extension/chrome     Chrome extension (feature modules for kick.com)
docs/                landing site
data/emoji           emoji list shared by Android and desktop
scripts/             build and translation scripts
vendor/              patched gpui, gpui-component and xattr
```

## Building

### Desktop

**Windows.** You need Rust stable with the MSVC toolchain, plus LLVM. Set `LIBCLANG_PATH` in a local `.cargo/config.toml` (ignored by git); BoringSSL's bindgen needs it. The player depends on telecine, which Cargo fetches from crates.io.

```powershell
cargo run -p kciktv-desktop                     # debug
./scripts/build-desktop.ps1                     # setup in artifacts/ (needs Inno Setup 6.6+)
```

**Linux.** On Debian or Ubuntu, install the build tools and libraries, then build with Cargo:

```sh
sudo apt install build-essential cmake nasm clang libclang-dev pkg-config perl git golang \
  libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-dev libx11-xcb-dev libxcb1-dev \
  libfontconfig-dev libfreetype-dev libvulkan-dev libasound2-dev libssl-dev libzstd-dev libva-dev
cargo run -p kciktv-desktop
scripts/linux-package.sh                         # .deb, .rpm and .tar.gz in artifacts/ (needs dpkg-dev and rpm)
```

On a Wayland session with XWayland the app runs through X11, so it can hide to the tray. The first start adds a desktop entry and icon under `~/.local/share` unless a package installed them.

**macOS.** You need the Xcode command line tools and CMake. The app runs from a bundle, so the Keychain can keep the vault key:

```sh
scripts/macos-app.sh debug                      # target/dist/KCIKTV.app (or `universal` for both Mac chips)
scripts/macos-dmg.sh target/dist/KCIKTV.app KCIKTV.dmg
```

The universal build needs `rustup target add aarch64-apple-darwin x86_64-apple-darwin`.

Release builds send anonymous usage counts only when `KCIKTV_GA_ID` (a GA4 measurement ID) and `KCIKTV_GA_SECRET` (its Measurement Protocol API secret) are set at build time; without them the app sends none.

### Android

You need the Android SDK, NDK r27 and r25 (the Rust core is built with r25), and `cargo install cargo-ndk`. Gradle builds the Rust core and its Kotlin bindings before it builds the app.

```bash
cp android/app/google-services.json.example android/app/google-services.json
gradle -p android assembleDebug
```

Pass `-PskipCargo` to reuse the last Rust build.

### Tests

```bash
cargo test -p kciktv-core -p kciktv-hls -p kciktv-player
```

## Translations

UI strings live in `android/app/src/main/res/shared/values*/strings.xml`. The desktop app compiles these same files in. Strings that only the desktop uses are in `apps/desktop/i18n/desktop.<lang>.json`.

To add a language:

1. Copy `values/strings.xml` to `values-<code>/strings.xml` and translate it. Keep the same keys in the same order.
2. Add the language to `android/app/src/main/java/dev/xacnio/kciktv/shared/util/SupportedLanguages.kt`.
3. Run `python3 scripts/verify_translations_strict.py`.

Supported: English, Turkish, Spanish, French, German, Arabic.

## License

MIT. Code under `vendor/` and `android/pine` keeps its own license.

## Support

[![Sponsor](https://img.shields.io/badge/Sponsor-GitHub-ea4aaa?logo=githubsponsors&logoColor=white)](https://github.com/sponsors/xacnio)

Maintainer: **xacnio** (Alperen Cetin)
