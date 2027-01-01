import React, { useEffect, useRef, useState } from 'react';
import {
  AndroidLogo, WindowsLogo, AppleLogo, LinuxLogo, Desktop, GoogleChromeLogo, GithubLogo, DownloadSimple, ArrowRight,
  ArrowUpRight, CaretDown, List, X, Heart, Television,
} from '@phosphor-icons/react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import rehypeRaw from 'rehype-raw';
import Doc from './Doc';
import { Window, Phone, Popup, Crop, shotUrl } from './Shots';

const getAssetPath = (path) => {
  const base = import.meta.env.BASE_URL;
  return base + (path.startsWith('/') ? path.slice(1) : path);
};

const GITHUB_REPO = 'https://github.com/xacnio/kcik-tv-app';
const RELEASES_URL = `${GITHUB_REPO}/releases`;
const SPONSOR_URL = 'https://github.com/sponsors/xacnio';
const CHROME_STORE_URL = 'https://chromewebstore.google.com/detail/kciktv/deohmnljbhahkmoecfcmmplbecamcicb';
/** A place on the home page, from any page (on the home page it only scrolls). */
const home = (hash = '') => `${import.meta.env.BASE_URL}${hash}`;
const PRIVACY_URL = `${import.meta.env.BASE_URL}privacy/`;
const TERMS_URL = `${import.meta.env.BASE_URL}terms/`;

/* ---------- small pieces ---------- */

const Reveal = ({ as: Tag = 'div', className = '', children, ...rest }) => {
  const ref = useRef(null);
  const [shown, setShown] = useState(false);
  useEffect(() => {
    const node = ref.current;
    if (!node || typeof IntersectionObserver === 'undefined') {
      setShown(true);
      return undefined;
    }
    const io = new IntersectionObserver(
      (entries) => {
        if (entries.some((e) => e.isIntersecting)) {
          setShown(true);
          io.disconnect();
        }
      },
      { rootMargin: '0px 0px -8% 0px' },
    );
    io.observe(node);
    return () => io.disconnect();
  }, []);
  return (
    <Tag ref={ref} className={`reveal ${shown ? 'is-in' : ''} ${className}`} {...rest}>
      {children}
    </Tag>
  );
};

/** The name in the brand font, its first K mirrored like the logo's. */
const Wordmark = ({ className = '' }) => (
  <span className={`font-display leading-none text-brand ${className}`} aria-label="KCIKTV">
    <span className="inline-block -scale-x-100" aria-hidden="true">K</span>
    <span aria-hidden="true">CIKTV</span>
  </span>
);

const SectionHead = ({ eyebrow, title, children, center = true }) => (
  <Reveal className={center ? 'mx-auto max-w-2xl text-center' : 'max-w-2xl'}>
    <div className="eyebrow">{eyebrow}</div>
    <h2 className="text-balance mt-3 font-display text-[30px] font-normal leading-[1.1] sm:text-[44px]">{title}</h2>
    {children && <div className="mt-4 space-y-3 text-[15px] leading-relaxed text-soft sm:text-[17px]">{children}</div>}
  </Reveal>
);

const Bullets = ({ items, className = 'space-y-2' }) => (
  <ul className={className}>
    {items.map((t) => (
      <li key={t} className="flex gap-3 text-[14px] leading-snug text-soft">
        <span className="mt-[7px] h-[5px] w-[5px] shrink-0 rounded-full bg-brand" />
        <span>{t}</span>
      </li>
    ))}
  </ul>
);

/** Label/value rows, like the apps' settings rows. */
const Specs = ({ rows }) => (
  <dl className="glass mt-6 overflow-hidden rounded-[18px] text-[14px]">
    {rows.map(([k, v], i) => (
      <div key={k} className={`grid gap-1 px-4 py-3 sm:grid-cols-[110px_1fr] sm:gap-4 ${i ? 'border-t border-white/[0.06]' : ''}`}>
        <dt className="text-muted">{k}</dt>
        <dd className="text-soft">{v}</dd>
      </div>
    ))}
  </dl>
);

/** Chips that pick a feature group, and the group's list. */
const FeatureGroups = ({ groups }) => {
  const [i, setI] = useState(0);
  const active = groups[i];
  return (
    <div className="mt-8">
      <div className="hide-scrollbar -mx-1 flex gap-1.5 overflow-x-auto px-1 pb-1 sm:flex-wrap" role="tablist" aria-label="Feature groups">
        {groups.map((g, n) => (
          <button
            key={g.label}
            role="tab"
            aria-selected={n === i}
            onClick={() => setI(n)}
            className={`flex h-8 shrink-0 items-center gap-2 rounded-full px-3.5 text-[13px] font-medium transition-colors ${
              n === i ? 'bg-white/[0.11] text-white' : 'text-muted hover:bg-white/[0.05] hover:text-white'
            }`}
          >
            {g.label}
            <span className={`text-[11px] ${n === i ? 'text-brand' : 'text-white/35'}`}>{g.items.length}</span>
          </button>
        ))}
      </div>
      <div className="glass mt-3 rounded-[18px] p-5">
        <Bullets items={active.items} className="grid gap-x-8 gap-y-2.5 sm:grid-cols-2" />
      </div>
    </div>
  );
};

/* ---------- nav ---------- */

const NAV_LINKS = [
  { href: home('#desktop'), id: 'desktop', label: 'Desktop' },
  { href: home('#android'), id: 'android', label: 'Android' },
  { href: home('#extension'), id: 'extension', label: 'Extension' },
  { href: home('#download'), id: 'download', label: 'Download' },
];

/** The section in view, for the nav. */
const useActiveSection = (ids) => {
  const [active, setActive] = useState(null);
  useEffect(() => {
    if (typeof IntersectionObserver === 'undefined') return undefined;
    const seen = new Map();
    const io = new IntersectionObserver(
      (entries) => {
        entries.forEach((e) => seen.set(e.target.id, e.isIntersecting));
        setActive(ids.find((id) => seen.get(id)) || null);
      },
      { rootMargin: '-45% 0px -50% 0px' },
    );
    ids.forEach((id) => {
      const el = document.getElementById(id);
      if (el) io.observe(el);
    });
    return () => io.disconnect();
  }, [ids]);
  return active;
};

const SECTION_IDS = NAV_LINKS.map((l) => l.id);
const NO_IDS = [];

const Navbar = ({ page }) => {
  const [open, setOpen] = useState(false);
  const active = useActiveSection(page === 'home' ? SECTION_IDS : NO_IDS);
  return (
    <header className="fixed inset-x-0 top-3 z-50 px-3 sm:top-4">
      <div className="float mx-auto flex h-14 max-w-5xl items-center justify-between rounded-full pl-5 pr-2">
        <a href={home('#top')} onClick={() => setOpen(false)} className="flex items-center gap-2.5">
          <img src={getAssetPath('logo.svg')} alt="" className="h-7 w-7 rounded-[7px]" />
          <Wordmark className="text-[17px]" />
        </a>

        <nav className="hidden items-center gap-1 md:flex" aria-label="Sections">
          {NAV_LINKS.map((l) => (
            <a
              key={l.href}
              href={l.href}
              className={`rounded-full px-3.5 py-1.5 text-sm transition-colors ${
                active === l.id ? 'bg-white/[0.09] text-white' : 'text-muted hover:text-white'
              }`}
            >
              {l.label}
            </a>
          ))}
        </nav>

        <div className="flex items-center gap-1.5">
          <a
            href={GITHUB_REPO}
            target="_blank"
            rel="noreferrer"
            aria-label="Source on GitHub"
            className="hidden h-10 w-10 place-items-center rounded-full text-muted transition-colors hover:bg-white/[0.08] hover:text-white sm:grid"
          >
            <GithubLogo size={20} />
          </a>
          <a href={home('#download')} className="btn btn-brand hidden h-10 px-5 sm:inline-flex">
            <DownloadSimple size={16} weight="bold" /> Download
          </a>
          <button
            onClick={() => setOpen(!open)}
            aria-label="Menu"
            aria-expanded={open}
            className="grid h-10 w-10 place-items-center rounded-full text-soft hover:bg-white/[0.08] md:hidden"
          >
            {open ? <X size={20} /> : <List size={20} />}
          </button>
        </div>
      </div>

      {open && (
        <nav className="float mx-auto mt-2 max-w-5xl rounded-[22px] p-2 md:hidden" aria-label="Sections">
          {[...NAV_LINKS, { href: GITHUB_REPO, label: 'GitHub', external: true }].map((l) => (
            <a
              key={l.href}
              href={l.href}
              onClick={() => setOpen(false)}
              {...(l.external ? { target: '_blank', rel: 'noreferrer' } : {})}
              className="block rounded-[14px] px-4 py-3 text-[15px] text-soft hover:bg-white/[0.06] hover:text-white"
            >
              {l.label}
            </a>
          ))}
        </nav>
      )}
    </header>
  );
};

/* ---------- hero ---------- */

const HERO_PLATFORMS = [
  { icon: AndroidLogo, name: 'Android' },
  { icon: Television, name: 'Android TV' },
  { icon: WindowsLogo, name: 'Windows' },
  { icon: AppleLogo, name: 'macOS' },
  { icon: LinuxLogo, name: 'Linux' },
  { icon: GoogleChromeLogo, name: 'Chrome' },
];

/** What a screenshot in the hero shows, under it. */
const DeviceLabel = ({ icon: Icon, name, short, where }) => (
  <div className="mt-4 flex flex-wrap items-center justify-center gap-x-2 gap-y-0.5 text-center text-[12px] sm:mt-5 sm:text-[13.5px]">
    <span className="inline-flex items-center gap-1.5 font-semibold text-white transition-colors group-hover:text-brand">
      <Icon size={16} weight="fill" />
      <span className="hidden sm:inline">{name}</span>
      <span className="sm:hidden">{short}</span>
    </span>
    <span className="hidden text-muted sm:inline">{where}</span>
  </div>
);

const Hero = () => (
  <section id="top" className="relative overflow-hidden pt-32 sm:pt-40">
    <div className="pointer-events-none absolute left-1/2 top-[38%] h-[520px] w-[1000px] max-w-[140vw] -translate-x-1/2 rounded-full bg-[var(--brand)] opacity-[0.07] blur-[130px]" />

    <div className="relative mx-auto max-w-4xl px-5 text-center sm:px-6">
      <Reveal>
        <a href="#desktop" className="glass glass-hover inline-flex h-8 items-center gap-2 rounded-full pl-1.5 pr-3.5 text-[12.5px] text-soft">
          <span className="tag tag-brand h-[22px]">New</span>
          <span className="hidden sm:inline">The desktop app and the Chrome extension</span>
          <span className="sm:hidden">Desktop app and Chrome extension</span>
          <ArrowRight size={13} />
        </a>
        <h1 className="text-balance mt-7 font-display text-[44px] font-normal leading-[1.02] sm:text-[68px] lg:text-[80px]">
          Kick on every <span className="text-brand">screen.</span>
        </h1>
        <p className="text-balance mx-auto mt-6 max-w-2xl text-[16px] leading-relaxed text-soft sm:text-[18px]">
          A free, open-source and unofficial Kick client. Android for phones, tablets and TVs, a native desktop app,
          and a Chrome extension for kick.com. No ads.
        </p>
        <div className="mt-9 flex flex-wrap justify-center gap-3">
          <a href="#download" className="btn btn-brand h-12 px-7 text-[15px]">
            <DownloadSimple size={18} weight="bold" /> Download
          </a>
          <a href={GITHUB_REPO} target="_blank" rel="noreferrer" className="btn btn-quiet h-12 px-7 text-[15px]">
            <GithubLogo size={18} /> Source code
          </a>
        </div>
        <div className="mt-8 flex flex-wrap justify-center gap-x-5 gap-y-2 text-[13px] text-muted">
          {HERO_PLATFORMS.map(({ icon: Icon, name, soon }) => (
            <span key={name} className="inline-flex items-center gap-1.5">
              <Icon size={16} weight="fill" className={soon ? 'text-white/40' : 'text-white/85'} />
              <span className={soon ? 'text-white/40' : ''}>{name}</span>
              {soon && <span className="text-[11px] text-white/30">soon</span>}
            </span>
          ))}
        </div>
      </Reveal>
    </div>

    <Reveal className="mx-auto mt-16 flex max-w-[1320px] items-end gap-3 px-4 pb-20 sm:mt-20 sm:gap-6 sm:px-6 sm:pb-28 lg:gap-8">
      <a href="#desktop" className="group min-w-0 flex-1">
        <Window name="desktop-watch" alt="The KCIKTV desktop app playing a stream with translated live captions" eager />
        <DeviceLabel icon={Desktop} name="Desktop app" short="Desktop" where="Windows · macOS · Linux" />
      </a>
      <a href="#android" className="group w-[22%] min-w-[84px] max-w-[260px] shrink-0">
        <Phone name="android-home" alt="The home screen of the KCIKTV Android app" eager />
        <DeviceLabel icon={AndroidLogo} name="Android app" short="Android" where="Phone, tablet, TV" />
      </a>
    </Reveal>
  </section>
);

const FACTS = [
  ['No ads', 'Free, and nothing in the way of the stream.'],
  ['One core', 'Android and desktop share one Rust core.'],
  ['6 languages', 'English, Turkish, German, Spanish, French and Arabic.'],
  ['MIT', 'Open source. Read it, build it, change it.'],
];

const Facts = () => (
  <section className="mx-auto max-w-6xl px-5 sm:px-6">
    <Reveal className="grid grid-cols-2 gap-3 lg:grid-cols-4">
      {FACTS.map(([k, v]) => (
        <div key={k} className="glass rounded-[20px] p-5">
          <div className="whitespace-nowrap font-display text-[18px] leading-none sm:text-[24px]">{k}</div>
          <p className="mt-2.5 text-[13.5px] leading-snug text-muted">{v}</p>
        </div>
      ))}
    </Reveal>
  </section>
);

/* ---------- apps ---------- */

const ANDROID_FEATURES = [
  {
    label: 'Player',
    items: [
      'No ads',
      'Low-latency playback (Amazon IVS)',
      'Adaptive quality and a data limit',
      'Live DVR: rewind the stream',
      'Past broadcasts and clips',
      'Playback speed 0.5–2×',
      'Vertical theatre mode',
      'Fullscreen, rotate and gestures',
      'Picture-in-picture, automatic',
      'Background audio',
      'Mini player: drag to shrink',
      'Screenshot in one tap',
      '6-band equalizer',
      'Stats overlay',
      'Media controls in the notification',
    ],
  },
  {
    label: 'Chat',
    items: [
      'Replies and threads',
      'Mentions with autocomplete',
      'Vibration, sound and push on mention',
      'Nick detection: alerts without @',
      'Highlights for you, mods, VIPs and OGs',
      'Adjustable text and emote size',
      'Timestamps and entry animations',
      'Floating emotes and combos',
      'Quick emote bar with recents',
      'Emote panel: global, channel, emoji, collectibles',
      'Pinned messages and gift banners',
      'Slow, sub-only and followers-only modes',
      'End-to-end encrypted messages with other KCIKTV users',
    ],
  },
  {
    label: 'Identity',
    items: [
      'Account level and level badge',
      'XP progress',
      'Global and channel badges, up to 4 shown',
      'Name colour',
      'Animated (APNG) badges',
    ],
  },
  {
    label: 'Moderation',
    items: [
      'Ban, timeout and unban',
      'Pin and unpin messages',
      'Edit stream title and category',
      'Channel chat settings',
      'Reward request queue',
    ],
  },
  {
    label: 'Rewards',
    items: [
      'Daily reward claim and roulette',
      'Collectibles inventory',
      'Predictions and polls',
      'Gift shop: KICKS, basic and level-up gifts',
      'Channel points and rewards',
      'Gifted subs',
    ],
  },
  {
    label: 'Discovery',
    items: [
      'Featured streams on Home',
      'Recently watched',
      'Following tab',
      'Top categories and popular clips',
      'Search with history',
      'Browse with filters and sort',
      'Vertical feed of streams and clips',
      'Language filter and hidden categories',
      'Channel pages with past broadcasts and socials',
    ],
  },
  {
    label: 'Accounts',
    items: [
      'Several accounts, switch without losing chat',
      'QR code sign-in on TV',
      'Email code, 2FA and Google sign-in',
      'Switch between TV and mobile interface',
      'Follow channels and categories',
    ],
  },
  {
    label: 'Device',
    items: [
      'Battery saver, per screen',
      'Thermal and adaptive performance',
      'In-app updates',
      'Six languages, follows the system',
      'Link previews and trusted domains',
      'Built-in browser',
    ],
  },
];

const PERMISSIONS = [
  ['INTERNET', 'Stream video and connect to Kick chat.'],
  ['ACCESS_NETWORK_STATE', 'Notice when you go offline or come back.'],
  ['POST_NOTIFICATIONS', 'Playback controls and mention alerts.'],
  ['FOREGROUND_SERVICE (MEDIA)', 'Keep playback running in the background.'],
  ['WAKE_LOCK', 'Keep the device awake during playback.'],
  ['REQUEST_INSTALL_PACKAGES', 'Install in-app updates.'],
  ['QUERY_ALL_PACKAGES', 'Find installed browsers for outside links.'],
  ['CAMERA', 'Scan QR codes to sign in on a TV.'],
  ['VIBRATE', 'Haptic feedback and mention alerts.'],
  ['STORAGE (Android 9 and older)', 'Save update APKs on older devices.'],
];

/** `os`: the word in a release file's name (KCIKTV_<version>_<os>_…). */
const DESKTOP_OS = [
  { icon: WindowsLogo, name: 'Windows', os: 'windows', state: 'x64 · ARM64' },
  { icon: AppleLogo, name: 'macOS', os: 'macos', state: 'Apple silicon · Intel' },
  { icon: LinuxLogo, name: 'Linux', os: 'linux', state: 'x64 · ARM64 · X11 and Wayland' },
];

const DESKTOP_FEATURES = [
  {
    label: 'Watching',
    items: [
      'Low-latency live player, no FFmpeg: HLS read by kciktv-hls, decoded on the GPU (Direct3D 11 on Windows)',
      'Past broadcasts with the chat replayed beside them, resumed where you left off',
      'Preview pictures over the seek bar',
      'Clip maker: up to the last three minutes, trimmed from 10 s to 3 min',
      'Clip feed and stream feed, one after another',
      'Pop-out player that stays on top; mini player on other pages',
      'Keeps playing as sound only from the tray',
      'Ctrl+Up / Ctrl+Down to step through live channels',
    ],
  },
  {
    label: 'Captions',
    items: [
      'Automatic captions from a local Whisper model with Silero VAD, CUDA first, CPU as fallback',
      'Translation by a local model (llama.cpp), an OpenAI-compatible server, DeepL or Google',
      'Models download only when you ask, in Settings',
      'Caption size, colours, edge and position; drag the captions where you want them',
      'Game mode: captions leave the GPU while a fullscreen game runs',
    ],
  },
  {
    label: 'Chat',
    items: [
      'Chats page: follow several chats at once, like a messenger, with mentions from all of them',
      'Any chat in a window of its own',
      'Polls, predictions, channel points, Kicks and the gifter leaderboard',
      'Ctrl+F search, slash commands, floating emotes',
      'End-to-end encrypted messages with other KCIKTV users',
    ],
  },
  {
    label: 'Moderation',
    items: [
      'Delete, timeout, ban, pin, chat modes, ban list and mod log',
      'Cross-ban: one user banned in every channel you moderate',
      'Unban requests, blocked words, AI moderation levels and raids',
      'Edit the stream title, category, language and mature flag',
    ],
  },
  {
    label: 'Discovery',
    items: [
      'Home, Browse, Following, Events, Search, category and channel pages',
      'Live preview when you hover a channel',
      'Daily reward, streak, drops progress and collectibles',
      'Watch time counts toward your level, rewards and drops',
    ],
  },
  {
    label: 'Security',
    items: [
      'Several Kick accounts, switched in place',
      'Sign in by email, TV QR code, a browser window or a token',
      'Approve a TV sign-in from the PC',
      'Saved secrets sealed with XChaCha20-Poly1305; the system keeps the key (DPAPI on Windows)',
      'App lock with a password, or Windows Hello on Windows',
      'Built-in WireGuard for the app only, no admin rights',
    ],
  },
  {
    label: 'System',
    items: [
      'System media controls and media keys',
      'Go-live notifications, opt-in',
      'Discord Rich Presence, opt-in',
      'Updates from GitHub releases, checked by size and SHA-256',
      'English, Turkish, Spanish, French, German and Arabic',
    ],
  },
];

const LINK_STEPS = [
  'Open kick.com and click the lock button in the top bar. A QR code shows.',
  'On your phone, open KCIKTV › Chats › Encrypted messages › Devices › Link a device.',
  'Scan the code. Your contacts and history come over to the browser.',
];

const AndroidPanel = () => (
  <div className="grid gap-12 lg:grid-cols-[1fr_0.92fr] lg:gap-14">
    <div className="min-w-0">
      <Specs
        rows={[
          ['Runs on', 'Android 6.0 and newer: phones, tablets, Android TV'],
          ['Video', 'Amazon IVS, low latency, with live rewind'],
          ['Core', 'The shared Rust core, called through UniFFI'],
          ['Updates', 'In the app, one channel for everyone'],
        ]}
      />
      <FeatureGroups groups={ANDROID_FEATURES} />
      <details className="group glass mt-4 overflow-hidden rounded-[18px]">
        <summary className="flex cursor-pointer list-none items-center justify-between gap-4 px-5 py-4 text-sm font-medium [&::-webkit-details-marker]:hidden">
          Permissions and why the app asks for them
          <CaretDown size={16} className="shrink-0 text-muted transition-transform group-open:rotate-180" />
        </summary>
        <dl className="grid gap-x-8 gap-y-4 border-t border-white/[0.06] px-5 py-5 sm:grid-cols-2">
          {PERMISSIONS.map(([name, desc]) => (
            <div key={name}>
              <dt className="break-words font-mono text-[12px] text-white">{name}</dt>
              <dd className="mt-1 text-[13px] text-muted">{desc}</dd>
            </div>
          ))}
        </dl>
      </details>
    </div>
    <div className="flex items-start justify-center gap-4 self-start sm:gap-6 lg:sticky lg:top-28 lg:pt-6">
      <div className="w-1/2 max-w-[270px]">
        <Phone name="android-watch" alt="Watching a stream with its chat in the Android app" />
      </div>
      <div className="w-1/2 max-w-[270px] pt-14">
        <Phone name="android-browse" alt="Browsing live channels in the Android app" />
      </div>
    </div>
  </div>
);

const DesktopPanel = () => (
  <div className="grid gap-12 lg:grid-cols-[0.9fr_1.1fr] lg:gap-14">
    <div className="min-w-0">
      <h3 className="text-[20px] font-semibold">Everything it does</h3>
      <Specs
        rows={[
          ['Built with', 'Rust and GPUI, on the same core as the Android app'],
          ['Video', 'Its own HLS reader, decoded on the GPU, no FFmpeg'],
          ['Install', 'Portable: unzip and run. Updates from GitHub releases'],
        ]}
      />
      <FeatureGroups groups={DESKTOP_FEATURES} />
    </div>
    <div className="min-w-0 self-start lg:sticky lg:top-28 lg:pt-2">
      <Window name="desktop-chats" alt="The Chats page of the desktop app with one chat open" />
      <p className="mt-4 text-center text-[13px] text-muted">The Chats page: every chat you follow, in one list.</p>
    </div>
  </div>
);

const ExtensionPanel = () => (
  <div className="grid gap-12 lg:grid-cols-[0.85fr_1.15fr] lg:gap-14">
    <div className="min-w-0">
      <h3 className="text-[20px] font-semibold">Module 1: encrypted messages</h3>
      <p className="mt-3 text-[15px] leading-relaxed text-soft">
        Write to other KCIKTV users from kick.com. The browser becomes a linked device of your account in the Android
        app: the phone keeps the identity key, the browser gets a device key of its own.
      </p>
      <Specs
        rows={[
          ['Protocol', 'The same as the apps: NIP-17 messages in NIP-59 gift wraps, encrypted with NIP-44.'],
          ['Transport', 'Public Nostr relays. The relays cannot read the messages.'],
          ['Storage', 'Sealed in the browser with a non-extractable AES-GCM key.'],
          ['Privacy', 'Presence, read receipts and who may write to you are your choice.'],
        ]}
      />
      <h4 className="mt-8 text-[14px] font-semibold">Link the browser</h4>
      <ol className="mt-3 space-y-3">
        {LINK_STEPS.map((s, i) => (
          <li key={s} className="flex gap-3 text-[14px] leading-snug text-soft">
            <span className="grid h-6 w-6 shrink-0 place-items-center rounded-full bg-[var(--brand-soft)] text-[12px] font-semibold text-brand">
              {i + 1}
            </span>
            <span className="pt-0.5">{s}</span>
          </li>
        ))}
      </ol>
    </div>
    <div className="min-w-0">
      <div className="mx-auto grid max-w-[620px] grid-cols-2 gap-4 sm:gap-6">
        <Popup name="extension-home" alt="The extension's toolbar popup with its modules" />
        <Popup name="extension-messenger" alt="The Messenger module in the extension's popup" className="mt-10" />
      </div>
      <p className="mt-4 text-center text-[13px] text-muted">The toolbar popup: modules, their switches and settings.</p>
    </div>
  </div>
);

const GALLERY = [
  ['desktop-home', 'Home', 'Followed channels, what is live and top categories'],
  ['desktop-browse', 'Browse', 'Live channels, categories and clips, with filters'],
  ['desktop-channel', 'Channel', 'The stream, past broadcasts, clips and the about page'],
  ['desktop-following', 'Following', 'Followed categories and who of yours is live'],
  ['desktop-category', 'Category', 'Everything live in one category'],
  ['desktop-events', 'Events', 'Events on Kick, live and coming up'],
];

const DesktopGallery = () => (
  <Reveal className="mt-4 grid grid-cols-2 gap-3 sm:gap-4 lg:grid-cols-3">
    {GALLERY.map(([name, title, text]) => (
      <a
        key={name}
        href={shotUrl(name)}
        target="_blank"
        rel="noreferrer"
        className="glass glass-hover group block rounded-[18px] p-2 sm:rounded-[22px] sm:p-4"
      >
        <Window name={name} alt={`The ${title} page of the desktop app`} className="shadow-none" />
        <div className="px-1 pb-0.5 pt-2.5 sm:pb-1 sm:pt-3.5">
          <h3 className="text-[13px] font-semibold transition-colors group-hover:text-brand sm:text-[15px]">{title}</h3>
          <p className="mt-1 hidden text-[13px] leading-snug text-muted sm:block">{text}</p>
        </div>
      </a>
    ))}
  </Reveal>
);

const PlatformSection = ({ id, eyebrow, title, intro, extra, children }) => (
  <section id={id} className="scroll-mt-24 py-24 sm:py-32">
    <div className="mx-auto max-w-6xl px-5 sm:px-6">
      <SectionHead eyebrow={eyebrow} title={title}>
        {intro}
      </SectionHead>
      {extra}
      {children}
    </div>
  </section>
);

const DesktopSection = () => (
  <PlatformSection
    id="desktop"
    eyebrow="Desktop app · new"
    title="A native app for Windows, macOS and Linux"
    intro={
      <p>
        Written in Rust with GPUI, the UI framework of the Zed editor. It draws on the GPU and has its own title bar,
        tray icon and keyboard shortcuts. One codebase runs on all three systems.
      </p>
    }
    extra={
      <Reveal className="mt-8 flex flex-wrap justify-center gap-2">
        {DESKTOP_OS.map(({ icon: Icon, name, state }) => (
          <span key={name} className="glass inline-flex h-10 items-center gap-2 rounded-full pl-3.5 pr-4 text-[13px]">
            <Icon size={17} weight="fill" className="text-white" />
            <span className="font-semibold">{name}</span>
            <span className="text-muted">{state}</span>
          </span>
        ))}
      </Reveal>
    }
  >
    <DesktopBento />
    <Reveal className="glass mt-4 rounded-[28px] p-5 sm:p-10">
      <DesktopPanel />
    </Reveal>
    <DesktopGallery />
  </PlatformSection>
);

const AndroidSection = () => (
  <PlatformSection
    id="android"
    eyebrow="Android app"
    title="Phone, tablet and Android TV"
    intro={
      <p>
        One app with a mobile interface for touch and a TV interface for the remote. The Kick API, chat and sessions
        run in the same Rust core as the desktop app. Video plays through the Amazon IVS player.
      </p>
    }
  >
    <Reveal className="glass mt-12 rounded-[28px] p-5 sm:p-10">
      <AndroidPanel />
    </Reveal>
  </PlatformSection>
);

const ExtensionSection = () => (
  <PlatformSection
    id="extension"
    eyebrow="Chrome extension · new"
    title="KCIKTV on kick.com"
    intro={
      <p>
        Adds features to kick.com in your browser. Each feature is a module with its own switch, and one switch pauses
        them all. Settings are in the toolbar popup and in a menu on kick.com.
      </p>
    }
    extra={
      <Reveal className="mt-8 flex justify-center">
        <a href={CHROME_STORE_URL} target="_blank" rel="noreferrer" className="btn btn-brand h-12 px-7 text-[15px]">
          <GoogleChromeLogo size={18} weight="fill" /> Add to Chrome <ArrowUpRight size={15} />
        </a>
      </Reveal>
    }
  >
    <Reveal className="glass mt-12 rounded-[28px] p-5 sm:p-10">
      <ExtensionPanel />
    </Reveal>
  </PlatformSection>
);

/* ---------- desktop features ---------- */

/* ---------- features ---------- */

const FeatureCard = ({ title, text, className = '', children }) => (
  <div className={`glass flex flex-col rounded-[22px] p-5 sm:p-6 ${className}`}>
    <h3 className="text-[17px] font-semibold">{title}</h3>
    <p className="mt-1.5 text-[14px] leading-relaxed text-muted">{text}</p>
    <div className="mt-5 flex-1" aria-hidden="true">{children}</div>
  </div>
);

const DesktopBento = () => (
  <Reveal className="mt-12 grid gap-4 md:grid-cols-2 lg:grid-cols-6">
    <FeatureCard
      className="md:col-span-2 lg:col-span-4 lg:row-span-2"
      title="Live captions, translated"
      text="Speech to text on your own machine with Whisper. Translate it locally, or with DeepL, Google or your own server."
    >
      <Crop name="feature-captions" alt="English captions with a Spanish translation over a stream" />
    </FeatureCard>
    <FeatureCard
      className="lg:col-span-2 lg:row-span-2"
      title="Every chat at once"
      text="Follow several chats like a messenger, with mentions from all of them."
    >
      <Crop name="feature-chats" alt="The list of followed chats" fill position="top" minHeight={260} />
    </FeatureCard>
    <FeatureCard className="lg:col-span-2" title="Low latency" text="Decoded on the GPU without FFmpeg. Rewind live, pick the quality, or keep only the sound.">
      <Crop name="feature-latency" alt="The player controls during live playback" fill position="bottom" minHeight={200} />
    </FeatureCard>
    <FeatureCard className="lg:col-span-2" title="Encrypted messages" text="Private chats with other KCIKTV users, linked to the app on your phone.">
      <Crop name="feature-e2e" alt="The encrypted messages page" fill position="top" minHeight={200} />
    </FeatureCard>
    <FeatureCard className="md:col-span-2 lg:col-span-2" title="Clips" text="Clip the last three minutes, trimmed the way you want.">
      <Crop name="feature-clip" alt="The clip editor with its trim handles" fill position="center" minHeight={200} />
    </FeatureCard>
    <FeatureCard className="lg:col-span-3" title="Moderation" text="Timeouts, bans, pins, chat modes, the mod log and cross-bans over your channels.">
      <Crop name="feature-mod" alt="The activity feed, the mod log and chat with mod actions" fill position="left top" minHeight={230} />
    </FeatureCard>
    <FeatureCard className="lg:col-span-3" title="Rewards and drops" text="Daily reward, streaks and drops progress. Watch time counts toward your level.">
      <Crop name="feature-rewards" alt="The rewards hub with level, streak and daily cases" fill position="left top" minHeight={230} />
    </FeatureCard>
  </Reveal>
);

/* ---------- download ---------- */

const formatBytes = (bytes) => {
  if (!bytes) return null;
  const k = 1024;
  const sizes = ['B', 'KB', 'MB', 'GB'];
  const i = Math.floor(Math.log(bytes) / Math.log(k));
  return `${parseFloat((bytes / k ** i).toFixed(1))} ${sizes[i]}`;
};

const formatDate = (dateStr) =>
  new Date(dateStr).toLocaleDateString('en-US', { day: 'numeric', month: 'short', year: 'numeric' });

// Asset matchers. Desktop builds are KCIKTV_<version>_windows_<x64|arm64>_setup.exe,
// KCIKTV_<version>_macos_universal.dmg and KCIKTV_<version>_linux_<arch>.<deb|rpm|tar.gz>.
// Android releases have one APK per ABI, KCIKTV-<version>-<abi>.apk, and a universal one, KCIKTV-<version>-all.apk
// (KCIKTV-<version>.apk up to 3.0.1).
const isApk = (a) => a.name.toLowerCase().endsWith('.apk');
const ABIS = ['arm64-v8a', 'armeabi-v7a', 'x86_64', 'x86'];
const apkOf = (abi) => (a) => a.name.toLowerCase().endsWith(`-${abi}.apk`);
const isUniversalApk = (a) => isApk(a) && !ABIS.some((abi) => apkOf(abi)(a));
/** The chips under the Android card, after the ARM64 button. */
const OTHER_APKS = [
  { label: 'ARMv7', icon: AndroidLogo, match: apkOf('armeabi-v7a') },
  { label: 'Universal · TV', icon: Television, match: isUniversalApk },
  { label: 'x86_64', icon: AndroidLogo, match: apkOf('x86_64') },
  { label: 'x86', icon: AndroidLogo, match: apkOf('x86') },
];
const desktopPackage = (suffix) => (a) => a.name.startsWith('KCIKTV_') && a.name.toLowerCase().endsWith(suffix);
const isDesktop = desktopPackage('_windows_x64_setup.exe');
/** The other systems' chips under the desktop card: one per package. */
const OTHER_PACKAGES = [
  { os: 'windows', label: 'Windows ARM64', match: desktopPackage('_windows_arm64_setup.exe') },
  { os: 'macos', label: 'macOS', match: desktopPackage('_macos_universal.dmg') },
  { os: 'linux', label: 'Linux .deb', match: desktopPackage('_linux_amd64.deb') },
  { os: 'linux', label: 'Linux .rpm', match: desktopPackage('_linux_x86_64.rpm') },
  { os: 'linux', label: 'Linux .tar.gz', match: desktopPackage('_linux_x86_64.tar.gz') },
  { os: 'linux', label: 'Linux ARM64 .deb', match: desktopPackage('_linux_arm64.deb') },
  { os: 'linux', label: 'Linux ARM64 .rpm', match: desktopPackage('_linux_aarch64.rpm') },
  { os: 'linux', label: 'Linux ARM64 .tar.gz', match: desktopPackage('_linux_aarch64.tar.gz') },
];
const isExtension = (a) => {
  const n = a.name.toLowerCase();
  return n.endsWith('.crx') || (n.endsWith('.zip') && /(extension|chrome)/.test(n));
};

// Each app releases under its own tags: Android `v…` (or `android-v…`), desktop `desktop-v…`, the extension
// `extension-v…`.
const tagOf = (r) => (r.tag_name || '').trim().toLowerCase();
const isDesktopTag = (r) => tagOf(r).startsWith('desktop-');
const isExtensionTag = (r) => tagOf(r).startsWith('extension-');
const isAndroidTag = (r) => /^v\d/.test(tagOf(r)) || tagOf(r).startsWith('android-');

// The newest release of one app that carries its file.
const findAsset = (releases, ofApp, match) => {
  for (const r of releases.filter(ofApp)) {
    const asset = r.assets?.find(match);
    if (asset) return { release: r, asset };
  }
  return null;
};

// What's new of a release's notes: the download buttons, install help and commit list that follow it are left to
// the cards above and the release page.
const whatsNew = (body = '') => {
  const text = body.replace(/\r\n/g, '\n');
  const ends = ['<!-- downloads -->', '\n### First start', '\n---', '\n<details>']
    .map((cut) => text.indexOf(cut))
    .filter((i) => i >= 0);
  return text.slice(0, Math.min(text.length, ...ends)).trim();
};

const Notes = ({ release }) => {
  const text = whatsNew(release.body);
  return (
    <>
      {text ? <MarkdownBody>{text}</MarkdownBody> : <p className="text-sm text-muted">No release notes.</p>}
      <a href={release.html_url} target="_blank" rel="noreferrer" className="link mt-3 inline-flex items-center gap-1 text-[13px]">
        Full notes on GitHub <ArrowUpRight size={13} />
      </a>
    </>
  );
};

const MarkdownBody = ({ children }) => (
  <ReactMarkdown
    remarkPlugins={[remarkGfm]}
    rehypePlugins={[rehypeRaw]}
    components={{
      a: ({ node, ...p }) => <a {...p} target="_blank" rel="noreferrer" className="link break-words" />,
      img: ({ node, ...p }) => <img {...p} alt={p.alt || ''} loading="lazy" className="my-3 h-auto max-w-full rounded-lg border border-line" />,
      p: ({ node, ...p }) => <p {...p} className="mb-2 text-sm leading-relaxed text-soft last:mb-0" />,
      h2: ({ node, ...p }) => <h2 {...p} className="mb-2 mt-4 text-[15px] font-semibold text-white first:mt-0" />,
      h3: ({ node, ...p }) => <h3 {...p} className="mb-2 mt-4 text-sm font-semibold text-white first:mt-0" />,
      ul: ({ node, ...p }) => <ul {...p} className="mb-2 list-disc space-y-1 pl-5 text-sm text-soft marker:text-muted" />,
      ol: ({ node, ...p }) => <ol {...p} className="mb-2 list-decimal space-y-1 pl-5 text-sm text-soft marker:text-muted" />,
      li: ({ node, ...p }) => <li {...p} className="break-words text-sm leading-relaxed" />,
      strong: ({ node, ...p }) => <strong {...p} className="font-semibold text-white" />,
      code: ({ node, ...p }) => <code {...p} className="rounded bg-surface-hi px-1.5 py-0.5 font-mono text-xs" />,
      hr: () => <hr className="my-4 border-line" />,
    }}
  >
    {children}
  </ReactMarkdown>
);

// One tab per app, each with its own releases (see tagOf).
const PLATFORMS = [
  {
    key: 'android',
    label: 'Android',
    icon: AndroidLogo,
    ofApp: isAndroidTag,
    match: isUniversalApk,
    file: 'APK',
    none: 'No Android release yet.',
  },
  {
    key: 'desktop',
    label: 'Desktop',
    icon: Desktop,
    ofApp: isDesktopTag,
    match: isDesktop,
    file: 'Windows',
    none: 'No desktop release yet. The first one shows here when it is out.',
  },
  {
    key: 'extension',
    label: 'Extension',
    icon: GoogleChromeLogo,
    ofApp: isExtensionTag,
    match: isExtension,
    file: 'Zip',
    none: 'No extension release yet. The first one shows here when it is out.',
  },
];

const PastVersionItem = ({ release, platform }) => {
  const file = release.assets?.find(platform.match);
  return (
    <details className="group border-t border-white/[0.06] first:border-t-0">
      <summary className="flex cursor-pointer list-none items-center gap-3 px-5 py-3.5 [&::-webkit-details-marker]:hidden">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="break-all font-mono text-[13px] text-white">{release.tag_name}</span>
            {release.prerelease && <span className="tag h-5 bg-surface-hi px-2 text-[10.5px] text-muted">Beta</span>}
          </div>
          <div className="mt-0.5 text-[12px] text-muted">
            {formatDate(release.published_at)}
            {file && ` · ${formatBytes(file.size)}`}
          </div>
        </div>
        {file && (
          <a
            href={file.browser_download_url}
            onClick={(e) => e.stopPropagation()}
            className="btn btn-quiet hidden h-8 px-3 text-[12px] sm:inline-flex"
          >
            <DownloadSimple size={14} /> {platform.file}
          </a>
        )}
        <CaretDown size={16} className="shrink-0 text-muted transition-transform group-open:rotate-180" />
      </summary>
      <div className="border-t border-white/[0.06] px-5 py-4">
        {file && (
          <a href={file.browser_download_url} className="btn btn-quiet mb-4 h-8 px-3 text-[12px] sm:hidden">
            <DownloadSimple size={14} /> {file.name}
          </a>
        )}
        <Notes release={release} />
      </div>
    </details>
  );
};

/** Release notes per platform: the newest release with that platform's file, and the ones before it. */
const ReleaseNotes = ({ releases }) => {
  const [key, setKey] = useState('android');
  const platform = PLATFORMS.find((p) => p.key === key);
  const own = releases.filter(platform.ofApp);
  const [latest, ...past] = own;
  return (
    <Reveal className="mt-14">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h3 className="text-[15px] font-semibold">What&apos;s new</h3>
        <div className="flex gap-1.5" role="tablist" aria-label="Platform">
          {PLATFORMS.map(({ key: k, label, icon: Icon }) => (
            <button
              key={k}
              role="tab"
              aria-selected={k === key}
              onClick={() => setKey(k)}
              className={`flex h-8 shrink-0 items-center gap-1.5 rounded-full px-3 text-[13px] font-medium transition-colors ${
                k === key ? 'bg-white/[0.11] text-white' : 'text-muted hover:bg-white/[0.05] hover:text-white'
              }`}
            >
              <Icon size={14} weight="fill" /> {label}
            </button>
          ))}
        </div>
      </div>
      {latest ? (
        <>
          <div className="panel mt-3 max-h-80 overflow-y-auto p-5">
            <div className="mb-3 flex flex-wrap items-center gap-2 text-[12px] text-muted">
              <span className="font-mono text-white">{latest.tag_name}</span>
              {latest.prerelease && <span className="tag h-5 bg-surface-hi px-2 text-[10.5px] text-muted">Beta</span>}
              <span>{formatDate(latest.published_at)}</span>
            </div>
            <Notes release={latest} />
          </div>
          {past.length > 0 && (
            <details className="group/past mt-6">
              <summary className="flex cursor-pointer list-none items-center gap-2 text-sm text-muted transition-colors hover:text-white [&::-webkit-details-marker]:hidden">
                Previous {platform.label.toLowerCase()} versions ({past.length})
                <CaretDown size={15} className="transition-transform group-open/past:rotate-180" />
              </summary>
              <div className="panel mt-4 overflow-hidden">
                {past.map((r) => <PastVersionItem key={r.id} release={r} platform={platform} />)}
              </div>
            </details>
          )}
        </>
      ) : (
        <div className="panel mt-3 p-5 text-sm text-muted">{platform.none}</div>
      )}
    </Reveal>
  );
};

/** `action` ({ href, label, icon }) takes the place of the download button (a store page, say). */
const DownloadCard = ({ icon: Icon, name, req, found, loading, buttonLabel, fallback, note, action, children }) => (
  <div className="glass flex flex-col rounded-[22px] p-6">
    <div className="flex items-center gap-3.5">
      <span className="grid h-12 w-12 shrink-0 place-items-center rounded-[14px] bg-white/[0.07]">
        <Icon size={24} weight="fill" />
      </span>
      <div className="min-w-0">
        <div className="text-[17px] font-semibold">{name}</div>
        <div className="text-[13px] text-muted">{req}</div>
      </div>
    </div>
    {children}
    <div className="mt-5 text-[13px] text-muted">
      {loading ? (
        <span className="inline-flex items-center gap-2">
          <span className="h-3.5 w-3.5 animate-spin rounded-full border-2 border-white/20 border-t-white" /> Checking releases…
        </span>
      ) : found ? (
        <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1">
          <span className="break-all font-mono text-white">{found.release.tag_name}</span>
          {found.release.prerelease && <span className="tag h-5 bg-white/[0.08] px-2 text-[10.5px]">Beta</span>}
          <span>{formatDate(found.release.published_at)}</span>
          {formatBytes(found.asset.size) && <span>· {formatBytes(found.asset.size)}</span>}
        </div>
      ) : (
        fallback && <p className="leading-relaxed">{fallback}</p>
      )}
    </div>
    {note && <p className="mt-2 text-[13px] leading-relaxed text-muted">{note}</p>}
    <div className="mt-auto pt-6">
      {action ? (
        <a href={action.href} target="_blank" rel="noreferrer" className="btn btn-brand h-11 w-full">
          <action.icon size={17} weight="bold" /> {action.label}
        </a>
      ) : found ? (
        <a href={found.asset.browser_download_url} className="btn btn-brand h-11 w-full">
          <DownloadSimple size={17} weight="bold" /> {buttonLabel}
        </a>
      ) : (
        <a href={RELEASES_URL} target="_blank" rel="noreferrer" className="btn btn-quiet h-11 w-full">
          Releases page <ArrowUpRight size={15} />
        </a>
      )}
    </div>
  </div>
);

const Chip = ({ icon: Icon, label, href, got }) => (
  <a
    href={href}
    {...(got ? {} : { target: '_blank', rel: 'noreferrer' })}
    className={`inline-flex h-7 items-center gap-1.5 rounded-full px-2.5 text-[12px] transition-colors ${got ? 'bg-[var(--brand-soft)] text-brand hover:brightness-125' : 'bg-white/[0.05] text-soft hover:bg-white/[0.09] hover:text-white'}`}
  >
    <Icon size={13} weight="fill" /> {label}
  </a>
);

const DownloadSection = () => {
  const [releases, setReleases] = useState([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState(null);

  useEffect(() => {
    fetch('https://api.github.com/repos/xacnio/kcik-tv-app/releases')
      .then((res) => {
        if (!res.ok) throw new Error('Could not reach GitHub. Try again later, or use the releases page.');
        return res.json();
      })
      .then((data) => {
        const sorted = data.sort((a, b) => new Date(b.published_at) - new Date(a.published_at));
        setReleases(sorted);
        setLoading(false);
      })
      .catch((err) => {
        setError(err.message);
        setLoading(false);
      });
  }, []);

  // The ARM64 APK of the newest Android release (most phones), or its universal one while it has no ABI APKs.
  const androidUniversal = findAsset(releases, isAndroidTag, isUniversalApk);
  const androidApk = (match) => androidUniversal?.release.assets.find(match);
  const arm64 = androidApk(apkOf('arm64-v8a'));
  const android = arm64 ? { release: androidUniversal.release, asset: arm64 } : androidUniversal;
  const androidOther = arm64 ? OTHER_APKS.map((p) => ({ ...p, got: androidApk(p.match) })).filter((p) => p.got) : [];
  const desktop = findAsset(releases, isDesktopTag, isDesktop);
  const desktopOther = OTHER_PACKAGES.map((p) => ({ ...p, got: findAsset(releases, isDesktopTag, p.match) }));
  const extension = findAsset(releases, isExtensionTag, isExtension);

  return (
    <section id="download" className="scroll-mt-24 py-24 sm:py-32">
      <div className="mx-auto max-w-6xl px-5 sm:px-6">
        <SectionHead eyebrow="Download" title="Get KCIKTV">
          <p>Every build comes from the project&apos;s GitHub releases.</p>
          <p className="text-[13px] text-muted sm:text-[14px]">
            KCIKTV is not approved by Kick, and Kick may restrict or ban accounts that use third-party clients. Use it
            at your own risk; see the{' '}
            <a href={TERMS_URL} className="link">terms of use</a>.
          </p>
        </SectionHead>

        {error && <p className="mt-8 text-center text-sm text-[#FF8A80]">{error}</p>}

        <Reveal className="mt-12 grid gap-4 md:grid-cols-3">
          <DownloadCard
            icon={AndroidLogo}
            name="Android"
            req="Phone, tablet, TV · Android 6.0+"
            found={android}
            loading={loading}
            buttonLabel={arm64 ? 'Download APK · ARM64' : 'Download APK'}
            fallback="No APK found in the releases."
            note={
              (arm64
                ? 'Most phones are ARM64. For Android TV, or when you are not sure, take Universal: it runs on every device. '
                : '') +
              'Allow installs from your browser or file manager when Android asks. Later updates install from inside the app.'
            }
          >
            {androidOther.length > 0 && (
              <div className="mt-4 flex flex-wrap gap-1.5">
                {androidOther.map(({ label, icon, got }) => (
                  <Chip key={label} icon={icon} label={label} href={got.browser_download_url} got />
                ))}
              </div>
            )}
          </DownloadCard>
          <DownloadCard
            icon={Desktop}
            name="Desktop"
            req="Windows · macOS · Linux"
            found={desktop}
            loading={loading}
            buttonLabel="Download for Windows"
            fallback="No desktop build is attached to a release yet. They will appear on the releases page."
            note={desktop ? 'Run the setup; it needs no admin rights. The app checks GitHub for updates and installs them.' : null}
          >
            <div className="mt-4 flex flex-wrap gap-1.5">
              {(desktopOther.some((p) => p.got)
                ? desktopOther.filter((p) => p.got)
                : DESKTOP_OS.filter((d) => d.os !== 'windows').map(({ os, name }) => ({ os, label: name, got: null }))
              ).map(({ os, label, got }) => (
                <Chip
                  key={label}
                  icon={DESKTOP_OS.find((d) => d.os === os).icon}
                  label={label}
                  href={got ? got.asset.browser_download_url : RELEASES_URL}
                  got={!!got}
                />
              ))}
            </div>
          </DownloadCard>
          <DownloadCard
            icon={GoogleChromeLogo}
            name="Chrome extension"
            req="Chrome 116+ · Chrome Web Store"
            found={extension}
            loading={loading}
            action={{ href: CHROME_STORE_URL, label: 'Add to Chrome', icon: GoogleChromeLogo }}
            note="Install it from the Chrome Web Store; Chrome keeps it up to date. The zip is for loading it unpacked."
          >
            {extension && (
              <div className="mt-4 flex flex-wrap gap-1.5">
                <Chip icon={DownloadSimple} label="zip" href={extension.asset.browser_download_url} got />
              </div>
            )}
          </DownloadCard>
        </Reveal>

        <div className="mx-auto max-w-4xl">
          {releases.length > 0 && <ReleaseNotes releases={releases} />}
        </div>
      </div>
    </section>
  );
};

/* ---------- footer ---------- */

const FooterLink = ({ href, children, external }) => (
  <a
    href={href}
    {...(external ? { target: '_blank', rel: 'noreferrer' } : {})}
    className="text-muted transition-colors hover:text-white"
  >
    {children}
  </a>
);

const Footer = () => (
  <footer className="px-3 pb-3 sm:px-4 sm:pb-4">
    <div className="glass mx-auto max-w-6xl rounded-[28px] px-6 py-10 sm:px-10 sm:py-12">
      <div className="grid grid-cols-2 gap-10 sm:grid-cols-[1.6fr_1fr_1fr]">
        <div className="col-span-2 sm:col-span-1">
          <div className="flex items-center gap-2.5">
            <img src={getAssetPath('logo.svg')} alt="" className="h-8 w-8 rounded-[8px]" />
            <Wordmark className="text-[19px]" />
          </div>
          <p className="mt-4 max-w-sm text-sm leading-relaxed text-muted">
            An unofficial, open-source Kick client for Android, desktop and Chrome. MIT licensed.
          </p>
          <a href={SPONSOR_URL} target="_blank" rel="noreferrer" className="btn btn-quiet mt-5 h-9 px-4">
            <Heart size={16} weight="fill" className="text-[#ff6fae]" /> Sponsor on GitHub
          </a>
        </div>
        <div>
          <h4 className="text-[13px] font-semibold">Apps</h4>
          <ul className="mt-4 space-y-2.5 text-sm">
            <li><FooterLink href={home('#android')}>Android</FooterLink></li>
            <li><FooterLink href={home('#desktop')}>Desktop</FooterLink></li>
            <li><FooterLink href={home('#extension')}>Chrome extension</FooterLink></li>
            <li><FooterLink href={home('#download')}>Download</FooterLink></li>
          </ul>
        </div>
        <div>
          <h4 className="text-[13px] font-semibold">Project</h4>
          <ul className="mt-4 space-y-2.5 text-sm">
            <li><FooterLink href={GITHUB_REPO} external>GitHub</FooterLink></li>
            <li><FooterLink href={`${GITHUB_REPO}/issues`} external>Report an issue</FooterLink></li>
            <li><FooterLink href={SPONSOR_URL} external>Sponsor</FooterLink></li>
            <li><FooterLink href={PRIVACY_URL}>Privacy policy</FooterLink></li>
            <li><FooterLink href={TERMS_URL}>Terms of use</FooterLink></li>
          </ul>
        </div>
      </div>

      <div className="mt-10 border-t border-white/[0.06] pt-6 text-[12.5px] leading-relaxed text-muted">
        <p>
          KCIKTV is an independent project. It is not affiliated with, authorized by or endorsed by Kick.com, Blerp or
          any other service it connects to. All trademarks belong to their owners and are used only to name those
          services. The apps host no content and come as is, without warranty. Kick may restrict or ban accounts that
          use third-party clients: you use KCIKTV at your own risk (see the{' '}
          <a href={TERMS_URL} className="underline decoration-white/30 underline-offset-2 hover:text-white">terms of use</a>). The screenshots on this page are of
          the real apps, run against a local demo server: the channels, people, chats and streams in them are made
          up. The category pictures are Kick's own.
        </p>
        <p className="mt-3">Made by xacnio.</p>
      </div>
    </div>
  </footer>
);

/* ---------- app ---------- */

/** Where each document's Markdown lives in the repository. */
const DOCS = {
  privacy: { source: 'docs/privacy_policy.md' },
  terms: { source: 'docs/terms_of_service.md' },
};

/** `page`: home, privacy or terms (each its own HTML page, see vite.config.js). */
function App({ page, markdown }) {
  const doc = DOCS[page];
  return (
    <div className="relative min-h-screen overflow-x-clip text-white">
      <div className="aurora" />
      <div className="relative z-10">
        <Navbar page={page} />
        {doc ? (
          <div className="pt-20">
            <Doc markdown={markdown} sourceUrl={`${GITHUB_REPO}/blob/master/${doc.source}`} />
          </div>
        ) : (
          <main>
            <Hero />
            <Facts />
            <DesktopSection />
            <AndroidSection />
            <ExtensionSection />
            <DownloadSection />
          </main>
        )}
        <Footer />
      </div>
    </div>
  );
}

export default App;
