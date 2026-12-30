import React, { useEffect, useRef, useState } from 'react';
import {
  AndroidLogo, WindowsLogo, AppleLogo, LinuxLogo, Desktop, GoogleChromeLogo, GithubLogo, DownloadSimple, ArrowRight,
  ArrowUpRight, CaretDown, List, X, Heart, Lightning, ChatsCircle, Subtitles, Scissors, ShieldCheck, UsersThree,
  LockKey, Gift,
} from '@phosphor-icons/react';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import rehypeRaw from 'rehype-raw';
import FeatureMock from './FeatureMocks';
import ExtensionMock from './ExtensionMock';
import Privacy from './Privacy';

const getAssetPath = (path) => {
  const base = import.meta.env.BASE_URL;
  return base + (path.startsWith('/') ? path.slice(1) : path);
};

const GITHUB_REPO = 'https://github.com/xacnio/kcik-tv-app';
const RELEASES_URL = `${GITHUB_REPO}/releases`;
const SPONSOR_URL = 'https://github.com/sponsors/xacnio';
const POLICY_SOURCE = `${GITHUB_REPO}/blob/master/docs/privacy_policy.md`;

// Desktop screenshots: add files to public/screenshots and list them here to replace the sketch.
// e.g. { src: 'screenshots/desktop-watch.png', caption: 'Watch page' }
const DESKTOP_SHOTS = [];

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

const SectionHead = ({ eyebrow, icon: Icon, title, children }) => (
  <Reveal className="max-w-2xl">
    <div className="flex items-center gap-2 text-muted">
      {Icon && <Icon size={18} />}
      <span className="eyebrow">{eyebrow}</span>
    </div>
    <h2 className="text-balance mt-3 font-display text-[27px] font-normal leading-[1.15] sm:text-[34px]">{title}</h2>
    {children && <div className="mt-4 space-y-3 text-[15px] leading-relaxed text-soft sm:text-base">{children}</div>}
  </Reveal>
);

const Bullets = ({ items, className = '' }) => (
  <ul className={`space-y-2 ${className}`}>
    {items.map((t) => (
      <li key={t} className="flex gap-3 text-[14px] leading-snug text-soft">
        <span className="mt-[7px] h-[5px] w-[5px] shrink-0 rounded-full bg-brand" />
        <span>{t}</span>
      </li>
    ))}
  </ul>
);

const Lightbox = ({ src, onClose }) => {
  useEffect(() => {
    if (!src) return undefined;
    const key = (e) => e.key === 'Escape' && onClose();
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [src, onClose]);
  if (!src) return null;
  return (
    <div
      className="fixed inset-0 z-[100] flex cursor-zoom-out items-center justify-center bg-black/90 p-4"
      onClick={onClose}
      role="dialog"
      aria-label="Screenshot"
    >
      <img src={src} alt="" className="max-h-[90vh] max-w-full rounded-xl border border-line object-contain" />
      <button
        onClick={onClose}
        aria-label="Close"
        className="floating absolute right-4 top-4 grid h-10 w-10 place-items-center rounded-full border border-line text-white/80 hover:text-white"
      >
        <X size={20} />
      </button>
    </div>
  );
};

/* ---------- nav ---------- */

const NAV_LINKS = [
  { href: '#android', label: 'Android' },
  { href: '#desktop', label: 'Desktop' },
  { href: '#extension', label: 'Extension' },
  { href: '#download', label: 'Download' },
];

const Navbar = () => {
  const [open, setOpen] = useState(false);
  return (
    <header className="floating sticky top-0 z-50 border-b border-line">
      <div className="mx-auto flex h-14 max-w-6xl items-center justify-between px-5 sm:px-6">
        <a href="#top" onClick={() => setOpen(false)} className="flex items-center gap-2.5">
          <img src={getAssetPath('logo.svg')} alt="" className="h-7 w-7" />
          <Wordmark className="text-[17px]" />
        </a>

        <nav className="hidden items-center gap-7 md:flex" aria-label="Sections">
          {NAV_LINKS.map((l) => (
            <a key={l.href} href={l.href} className="text-sm text-muted transition-colors hover:text-white">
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
            className="hidden h-9 w-9 place-items-center rounded-full text-muted transition-colors hover:bg-surface-hi hover:text-white sm:grid"
          >
            <GithubLogo size={20} />
          </a>
          <a href="#download" className="btn btn-brand hidden h-9 px-4 sm:inline-flex">Download</a>
          <button
            onClick={() => setOpen(!open)}
            aria-label="Menu"
            aria-expanded={open}
            className="grid h-9 w-9 place-items-center rounded-full text-soft hover:bg-surface-hi md:hidden"
          >
            {open ? <X size={20} /> : <List size={20} />}
          </button>
        </div>
      </div>

      {open && (
        <nav className="border-t border-line px-3 py-2 md:hidden" aria-label="Sections">
          {[...NAV_LINKS, { href: GITHUB_REPO, label: 'GitHub', external: true }].map((l) => (
            <a
              key={l.href}
              href={l.href}
              onClick={() => setOpen(false)}
              {...(l.external ? { target: '_blank', rel: 'noreferrer' } : {})}
              className="block rounded-xl px-3 py-2.5 text-[15px] text-soft hover:bg-surface hover:text-white"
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

const PLATFORMS = [
  {
    id: 'android',
    icon: AndroidLogo,
    name: 'Android',
    where: 'Phone, tablet, Android TV',
    line: 'TV and mobile interfaces in one app, with the Amazon IVS player.',
    meta: 'APK · Android 6.0+',
  },
  {
    id: 'desktop',
    icon: Desktop,
    name: 'Desktop',
    where: 'Windows, macOS, Linux · new',
    line: 'A native Rust app: GPU video, every chat at once, live captions on your machine.',
    meta: 'Windows x64 now · macOS and Linux next',
  },
  {
    id: 'extension',
    icon: GoogleChromeLogo,
    name: 'Chrome extension',
    where: 'kick.com, new',
    line: 'Adds features to kick.com. First: encrypted messages.',
    meta: 'Chrome 116+',
  },
];

const Hero = () => (
  <section id="top" className="scroll-mt-20">
    <div className="mx-auto grid max-w-6xl gap-12 px-5 pb-16 pt-14 sm:px-6 sm:pt-20 lg:grid-cols-[1fr_1.05fr] lg:items-center lg:gap-14 lg:pb-20">
      <Reveal>
        <span className="tag border border-line bg-surface text-muted">Unofficial · open source · MIT</span>
        <h1 className="text-balance mt-5 font-display text-[36px] font-normal leading-[1.08] sm:text-[50px]">
          A Kick client for Android, desktop and Chrome.
        </h1>
        <p className="mt-5 max-w-xl text-base leading-relaxed text-soft sm:text-[17px]">
          KCIKTV is free and has no ads. The Android and desktop apps share one Rust core for the Kick API,
          chat and sessions. The Chrome extension adds features to kick.com itself.
        </p>
        <div className="mt-8 flex flex-wrap gap-3">
          <a href="#download" className="btn btn-brand h-11 px-6">
            <DownloadSimple size={18} weight="bold" /> Download
          </a>
          <a href={GITHUB_REPO} target="_blank" rel="noreferrer" className="btn btn-quiet h-11 px-6">
            <GithubLogo size={18} /> Source code
          </a>
        </div>
      </Reveal>

      <Reveal className="relative pb-10 sm:pb-14">
        <div className="overflow-hidden rounded-2xl border border-line bg-surface">
          <img
            src={getAssetPath('screenshots/tv-home.png')}
            alt="KCIKTV home screen on Android TV"
            className="block w-full"
            width="1920"
            height="1080"
          />
        </div>
        <div className="absolute -bottom-1 right-4 w-[26%] min-w-[96px] max-w-[170px] overflow-hidden rounded-[22px] border-[5px] border-[#1A1C20] bg-page sm:right-8">
          <img
            src={getAssetPath('screenshots/mobile-feed.png')}
            alt="KCIKTV feed on a phone"
            className="block w-full"
            width="1344"
            height="2992"
          />
        </div>
      </Reveal>
    </div>

    <div className="mx-auto max-w-6xl px-5 pb-20 sm:px-6">
      <Reveal className="panel grid overflow-hidden md:grid-cols-3">
        {PLATFORMS.map(({ id, icon: Icon, name, where, line, meta }, i) => (
          <a
            key={id}
            href={`#${id}`}
            className={`group flex flex-col p-5 transition-colors hover:bg-white/[0.025] sm:p-6 ${i > 0 ? 'border-t border-line md:border-l md:border-t-0' : ''}`}
          >
            <div className="flex items-center gap-2.5">
              <Icon size={20} className="text-white" />
              <span className="text-[15px] font-semibold">{name}</span>
              <ArrowRight size={15} className="ml-auto text-muted transition-transform group-hover:translate-x-0.5 group-hover:text-white" />
            </div>
            <div className="mt-1 text-[13px] text-muted">{where}</div>
            <p className="mt-3 text-[14px] leading-snug text-soft">{line}</p>
            <div className="mt-auto pt-4 font-mono text-[12px] text-muted">{meta}</div>
          </a>
        ))}
      </Reveal>
    </div>
  </section>
);

/* ---------- android ---------- */

const ANDROID_SHOTS = {
  tv: {
    label: 'TV',
    items: [
      { src: 'screenshots/tv-home.png', caption: 'Home' },
      { src: 'screenshots/tv-player.png', caption: 'Player' },
      { src: 'screenshots/tv-chat.png', caption: 'Chat overlay' },
    ],
  },
  mobile: {
    label: 'Phone',
    items: [
      { src: 'screenshots/mobile-feed.png', caption: 'Feed' },
      { src: 'screenshots/mobile-player.png', caption: 'Player' },
      { src: 'screenshots/mobile-category-view.png', caption: 'Category' },
      { src: 'screenshots/mobile-settings.png', caption: 'Settings' },
    ],
  },
  tablet: {
    label: 'Tablet',
    items: [
      { src: 'screenshots/tablet-home.png', caption: 'Home' },
      { src: 'screenshots/tablet-player.png', caption: 'Player' },
    ],
  },
};

const ANDROID_FEATURES = [
  {
    label: 'Player',
    shot: 'screenshots/mobile-player.png',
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
    mock: 'chat',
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
    mock: 'identity',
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
    shot: 'screenshots/mobile-player.png',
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
    mock: 'rewards',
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
    shot: 'screenshots/mobile-feed.png',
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
    shot: 'screenshots/mobile-settings.png',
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
    mock: 'settings',
    items: [
      'Battery saver, per screen',
      'Thermal and adaptive performance',
      'In-app updates, stable and beta',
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

const Segmented = ({ options, value, onChange, label }) => (
  <div role="tablist" aria-label={label} className="inline-flex rounded-full border border-line bg-surface p-1">
    {options.map(([key, text]) => (
      <button
        key={key}
        role="tab"
        aria-selected={value === key}
        onClick={() => onChange(key)}
        className={`h-8 rounded-full px-4 text-[13px] font-medium transition-colors ${
          value === key ? 'bg-surface-hi text-white' : 'text-muted hover:text-white'
        }`}
      >
        {text}
      </button>
    ))}
  </div>
);

const AndroidSection = () => {
  const [device, setDevice] = useState('tv');
  const [cat, setCat] = useState(0);
  const [lightbox, setLightbox] = useState(null);
  const shots = ANDROID_SHOTS[device];
  const isPhone = device === 'mobile';
  const active = ANDROID_FEATURES[cat];

  return (
    <section id="android" className="scroll-mt-14 border-t border-line py-20 sm:py-24">
      <div className="mx-auto max-w-6xl px-5 sm:px-6">
        <SectionHead eyebrow="Android" icon={AndroidLogo} title="Phone, tablet and Android TV">
          <p>
            One Kotlin app with a TV interface for the remote and a mobile interface for touch. The Kick API, chat and
            sessions now run in the shared Rust core, called through UniFFI. Video plays through the Amazon IVS player.
          </p>
        </SectionHead>

        <Reveal className="mt-10">
          <Segmented
            label="Device"
            value={device}
            onChange={setDevice}
            options={Object.entries(ANDROID_SHOTS).map(([k, v]) => [k, v.label])}
          />
          <div
            className={`hide-scrollbar -mx-5 mt-6 flex snap-x gap-4 overflow-x-auto px-5 pb-2 sm:mx-0 sm:px-0 ${isPhone ? '' : 'sm:grid sm:overflow-visible'} ${
              device === 'tv' ? 'sm:grid-cols-3' : device === 'tablet' ? 'sm:grid-cols-2' : ''
            }`}
          >
            {shots.items.map((s) => (
              <button
                key={s.src}
                onClick={() => setLightbox(getAssetPath(s.src))}
                className={`group shrink-0 snap-start text-left ${isPhone ? 'w-[46%] max-w-[210px] sm:w-[200px]' : 'w-[85%] sm:w-auto'}`}
              >
                <div
                  className={`overflow-hidden border bg-surface transition-colors group-hover:border-line-hi ${
                    isPhone ? 'rounded-[22px] border-[5px] border-[#1A1C20]' : 'rounded-xl border-line'
                  }`}
                >
                  <img src={getAssetPath(s.src)} alt={`${shots.label}: ${s.caption}`} loading="lazy" className="block w-full" />
                </div>
                <div className="mt-2 text-[13px] text-muted group-hover:text-white">{s.caption}</div>
              </button>
            ))}
          </div>
        </Reveal>

        <Reveal className="mt-16 grid gap-8 lg:grid-cols-[200px_1fr_230px] lg:gap-10">
          <div className="hide-scrollbar -mx-5 flex gap-1 overflow-x-auto px-5 lg:mx-0 lg:flex-col lg:px-0" role="tablist" aria-label="Feature groups">
            {ANDROID_FEATURES.map((c, i) => (
              <button
                key={c.label}
                role="tab"
                aria-selected={i === cat}
                onClick={() => setCat(i)}
                className={`flex shrink-0 items-center justify-between gap-4 rounded-xl px-3.5 py-2 text-left text-sm transition-colors ${
                  i === cat ? 'bg-surface-hi text-white' : 'text-muted hover:text-white'
                }`}
              >
                <span>{c.label}</span>
                <span className="hidden font-mono text-[12px] text-muted lg:inline">{c.items.length}</span>
              </button>
            ))}
          </div>

          <div className="panel p-5 sm:p-6">
            <h3 className="text-[15px] font-semibold">{active.label}</h3>
            <Bullets items={active.items} className="mt-4 grid gap-x-8 sm:grid-cols-2 sm:space-y-0 sm:gap-y-2.5" />
          </div>

          <div className="hidden justify-center lg:flex">
            <FeatureMock mock={active.mock} shotSrc={active.shot ? getAssetPath(active.shot) : undefined} />
          </div>
        </Reveal>

        <Reveal className="mt-8">
          <details className="group panel overflow-hidden">
            <summary className="flex cursor-pointer list-none items-center justify-between gap-4 px-5 py-4 text-sm font-medium sm:px-6 [&::-webkit-details-marker]:hidden">
              Android permissions and why the app asks for them
              <CaretDown size={16} className="shrink-0 text-muted transition-transform group-open:rotate-180" />
            </summary>
            <dl className="grid gap-x-10 gap-y-4 border-t border-line px-5 py-5 sm:grid-cols-2 sm:px-6">
              {PERMISSIONS.map(([name, desc]) => (
                <div key={name}>
                  <dt className="break-words font-mono text-[12px] text-white">{name}</dt>
                  <dd className="mt-1 text-[13px] text-muted">{desc}</dd>
                </div>
              ))}
            </dl>
          </details>
        </Reveal>
      </div>
      <Lightbox src={lightbox} onClose={() => setLightbox(null)} />
    </section>
  );
};

/* ---------- desktop ---------- */

const DESKTOP_OS = [
  { icon: WindowsLogo, name: 'Windows', state: 'Available', ready: true },
  { icon: AppleLogo, name: 'macOS', state: 'In progress' },
  { icon: LinuxLogo, name: 'Linux', state: 'In progress' },
];

const DESKTOP_HIGHLIGHTS = [
  { icon: Lightning, title: 'Low-latency player', text: 'Live video decoded on the GPU, no FFmpeg. Rewind live, pop the player out, or keep it as sound in the tray.' },
  { icon: ChatsCircle, title: 'Every chat at once', text: 'Follow several chats like a messenger, with mentions from all of them. Any chat in a window of its own.' },
  { icon: Subtitles, title: 'Live captions', text: 'Speech to text on your own machine with Whisper. Translate locally, or with DeepL, Google or your own server.' },
  { icon: Scissors, title: 'Clips and past broadcasts', text: 'Clip the last three minutes. Past broadcasts replay their chat beside the video and resume where you left off.' },
  { icon: ShieldCheck, title: 'Moderation', text: 'Bans, timeouts, chat modes, mod log, cross-ban over your channels, unban requests and stream info.' },
  { icon: UsersThree, title: 'Several accounts', text: 'Switch Kick accounts in place. Tokens sealed on disk, an optional app lock.' },
  { icon: LockKey, title: 'Encrypted messages', text: 'End-to-end encrypted chats with other KCIKTV users, linked to the app on your phone.' },
  { icon: Gift, title: 'Rewards and drops', text: 'Daily reward, streaks and drops progress. Watch time counts toward your level.' },
];

const OsRow = () => (
  <div className="mt-6 flex flex-wrap gap-2">
    {DESKTOP_OS.map(({ icon: Icon, name, state, ready }) => (
      <span key={name} className="inline-flex h-9 items-center gap-2 rounded-full border border-line bg-surface pl-3 pr-3.5 text-[13px]">
        <Icon size={16} weight="fill" className="text-white" />
        <span className="font-semibold">{name}</span>
        <span className={ready ? 'text-brand' : 'text-muted'}>{state}</span>
      </span>
    ))}
  </div>
);

const DesktopHighlights = () => (
  <Reveal className="panel mt-14 grid overflow-hidden sm:grid-cols-2 lg:grid-cols-4">
    {DESKTOP_HIGHLIGHTS.map(({ icon: Icon, title, text }, i) => (
      <div
        key={title}
        className={`p-5 sm:p-6 ${i > 0 ? 'border-t border-line' : ''} ${i === 1 ? 'sm:border-t-0' : ''} ${i % 2 ? 'sm:border-l' : ''} ${i < 4 ? 'lg:border-t-0' : ''} ${i % 4 ? 'lg:border-l' : 'lg:border-l-0'}`}
      >
        <Icon size={22} className="text-brand" />
        <h3 className="mt-4 text-[15px] font-semibold">{title}</h3>
        <p className="mt-1.5 text-[14px] leading-relaxed text-soft">{text}</p>
      </div>
    ))}
  </Reveal>
);

const DESKTOP_FEATURES = [
  {
    title: 'Watching',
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
    title: 'Captions and translation',
    items: [
      'Automatic captions from a local Whisper model with Silero VAD, CUDA first, CPU as fallback',
      'Translation by a local model (llama.cpp), an OpenAI-compatible server, DeepL or Google',
      'Models download only when you ask, in Settings',
      'Caption size, colours, edge and position; drag the captions where you want them',
      'Game mode: captions leave the GPU while a fullscreen game runs',
    ],
  },
  {
    title: 'Chat',
    items: [
      'Chats page: follow several chats at once, like a messenger, with mentions from all of them',
      'Any chat in a window of its own',
      'Polls, predictions, channel points, Kicks and the gifter leaderboard',
      'Ctrl+F search, slash commands, floating emotes',
      'End-to-end encrypted messages with other KCIKTV users',
    ],
  },
  {
    title: 'Moderation',
    items: [
      'Delete, timeout, ban, pin, chat modes, ban list and mod log',
      'Cross-ban: one user banned in every channel you moderate',
      'Unban requests, blocked words, AI moderation levels and raids',
      'Edit the stream title, category, language and mature flag',
    ],
  },
  {
    title: 'Discovery and rewards',
    items: [
      'Home, Browse, Following, Events, Search, category and channel pages',
      'Live preview when you hover a channel',
      'Daily reward, streak, drops progress and collectibles',
      'Watch time counts toward your level, rewards and drops',
    ],
  },
  {
    title: 'Accounts and security',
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
    title: 'On your system',
    items: [
      'System media controls and media keys',
      'Go-live notifications, opt-in',
      'Discord Rich Presence, opt-in',
      'Updates from GitHub releases, checked by size and SHA-256',
      'English, Turkish, Spanish, French, German and Arabic',
    ],
  },
];

// A labelled layout sketch of the watch page, not a screenshot.
const WindowSketch = () => {
  const Label = ({ children }) => <span className="font-mono text-[10.5px] text-muted sm:text-[11px]">{children}</span>;
  const Bar = ({ w, className = '' }) => <span className={`block h-[6px] rounded-full bg-white/[0.08] ${className}`} style={{ width: w }} />;
  return (
    <figure>
      <div className="overflow-hidden rounded-2xl border border-line bg-[#0E0F12]" aria-hidden="true">
        <div className="flex h-10 items-center gap-3 border-b border-line px-3 sm:px-4">
          <img src={getAssetPath('logo.svg')} alt="" className="h-5 w-5" />
          <div className="mx-auto flex h-6 w-[38%] items-center rounded-full border border-line bg-surface px-3">
            <Label>Search</Label>
          </div>
          <span className="hidden h-6 items-center rounded-full border border-line px-2.5 sm:flex"><Label>Daily reward</Label></span>
          <span className="h-6 w-6 rounded-full bg-surface-hi" />
          <span className="hidden gap-2 pl-1 sm:flex">
            <span className="h-2.5 w-2.5 rounded-full bg-white/10" />
            <span className="h-2.5 w-2.5 rounded-full bg-white/10" />
            <span className="h-2.5 w-2.5 rounded-full bg-white/10" />
          </span>
        </div>
        <div className="grid grid-cols-[52px_1fr] sm:grid-cols-[150px_1fr_190px]">
          <div className="space-y-3 border-r border-line p-2.5 sm:p-3">
            <span className="hidden sm:block"><Label>Followed</Label></span>
            {[70, 55, 80, 60, 45, 65, 50].map((w, i) => (
              <div key={i} className="flex items-center gap-2">
                <span className={`h-6 w-6 shrink-0 rounded-full ${i < 3 ? 'ring-2 ring-brand ring-offset-2 ring-offset-[#0E0F12]' : ''} bg-white/10`} />
                <span className="hidden flex-1 sm:block"><Bar w={`${w}%`} /></span>
              </div>
            ))}
          </div>
          <div className="flex flex-col p-2.5 sm:p-3">
            <div className="relative grid aspect-video place-items-center rounded-xl border border-line bg-black">
              <Label>Player</Label>
              <span className="tag absolute left-2.5 top-2.5 h-5 bg-brand px-2 text-[10px] font-bold text-brand-ink">LIVE</span>
              <span className="absolute inset-x-3 bottom-3 h-[3px] rounded-full bg-white/10">
                <span className="block h-full w-[94%] rounded-full bg-white/40" />
              </span>
            </div>
            <div className="mt-3 flex items-center gap-2.5">
              <span className="h-8 w-8 shrink-0 rounded-full bg-white/10" />
              <div className="flex-1 space-y-1.5">
                <Bar w="40%" className="bg-white/20" />
                <Bar w="62%" />
              </div>
              <span className="hidden h-7 items-center rounded-full px-3 sm:flex" style={{ background: 'var(--brand-soft)' }}>
                <span className="font-mono text-[10.5px] text-brand">Follow</span>
              </span>
            </div>
          </div>
          <div className="col-span-2 border-t border-line p-2.5 sm:col-span-1 sm:border-l sm:border-t-0 sm:p-3">
            <Label>Chat</Label>
            <div className="mt-3 space-y-2.5">
              {[85, 60, 72, 50, 90, 66, 40, 78].map((w, i) => (
                <div key={i} className="flex items-center gap-1.5">
                  <span className="h-[6px] w-6 shrink-0 rounded-full" style={{ background: ['#60a5fa', '#f472b6', '#fbbf24', 'var(--brand)', '#a78bfa'][i % 5] }} />
                  <Bar w={`${w}%`} />
                </div>
              ))}
            </div>
            <div className="mt-4 h-7 rounded-full border border-line bg-surface" />
          </div>
        </div>
      </div>
      <figcaption className="mt-3 text-[12px] text-muted">The watch page layout (sketch).</figcaption>
    </figure>
  );
};

const DesktopShots = () => {
  const [lightbox, setLightbox] = useState(null);
  return (
    <div className="grid gap-4 sm:grid-cols-2">
      {DESKTOP_SHOTS.map((s, i) => (
        <button key={s.src} onClick={() => setLightbox(getAssetPath(s.src))} className={`group text-left ${i === 0 ? 'sm:col-span-2' : ''}`}>
          <div className="overflow-hidden rounded-xl border border-line bg-surface group-hover:border-line-hi">
            <img src={getAssetPath(s.src)} alt={`Desktop app: ${s.caption}`} loading="lazy" className="block w-full" />
          </div>
          <div className="mt-2 text-[13px] text-muted">{s.caption}</div>
        </button>
      ))}
      <Lightbox src={lightbox} onClose={() => setLightbox(null)} />
    </div>
  );
};

const DesktopSection = () => (
  <section id="desktop" className="scroll-mt-14 border-t border-line py-20 sm:py-24">
    <div className="mx-auto max-w-6xl px-5 sm:px-6">
      <div className="grid gap-10 lg:grid-cols-[0.9fr_1.1fr] lg:items-center lg:gap-14">
        <div>
          <SectionHead eyebrow="Desktop · new" icon={Desktop} title="One desktop app for Windows, macOS and Linux">
            <p>
              Written in Rust with GPUI, the UI framework of the Zed editor, on the same core as the Android app. It
              draws on the GPU and has its own title bar, tray icon and keyboard shortcuts.
            </p>
            <p>The Windows build is out. macOS and Linux builds come from the same code and are on the way.</p>
          </SectionHead>
          <Reveal>
            <OsRow />
          </Reveal>
        </div>
        <Reveal>{DESKTOP_SHOTS.length ? <DesktopShots /> : <WindowSketch />}</Reveal>
      </div>

      <DesktopHighlights />

      <details className="group mt-6 rounded-2xl border border-line">
        <summary className="flex cursor-pointer list-none items-center justify-between px-5 py-4 text-[14px] font-semibold sm:px-6 [&::-webkit-details-marker]:hidden">
          Every desktop feature
          <CaretDown size={16} className="text-muted transition-transform group-open:rotate-180" />
        </summary>
        <div className="columns-1 gap-10 border-t border-line px-5 pt-8 sm:columns-2 sm:px-6 lg:columns-3">
          {DESKTOP_FEATURES.map((g) => (
            <div key={g.title} className="mb-8 break-inside-avoid">
              <h3 className="border-b border-line pb-2.5 text-[15px] font-semibold">{g.title}</h3>
              <Bullets items={g.items} className="mt-4" />
            </div>
          ))}
        </div>
      </details>
    </div>
  </section>
);

/* ---------- extension ---------- */

const LINK_STEPS = [
  'Open kick.com and click the lock button in the top bar. A QR code shows.',
  'On your phone, open KCIKTV › Chats › Encrypted messages › Devices › Link a device.',
  'Scan the code. Your contacts and history come over to the browser.',
];

const ExtensionSection = () => (
  <section id="extension" className="scroll-mt-14 border-t border-line py-20 sm:py-24">
    <div className="mx-auto max-w-6xl px-5 sm:px-6">
      <SectionHead eyebrow="Chrome extension · new" icon={GoogleChromeLogo} title="KCIKTV on kick.com">
        <p>
          The extension adds features to kick.com in your browser. Each feature is a module with its own switch and
          settings, and one switch pauses them all. Settings are in the toolbar popup and in a menu on kick.com.
        </p>
      </SectionHead>

      <div className="mt-12 grid gap-12 xl:grid-cols-[1fr_auto] xl:gap-14">
        <Reveal className="max-w-xl">
          <div className="flex items-center gap-3">
            <span className="tag tag-brand">Module 1</span>
            <h3 className="text-lg font-semibold">Encrypted messages</h3>
          </div>
          <p className="mt-4 text-[15px] leading-relaxed text-soft">
            Write to other KCIKTV users from kick.com, end to end encrypted. The browser is a linked device of your
            account in the Android app: the phone keeps the identity key, the browser gets a device key of its own.
          </p>

          <dl className="mt-6 divide-y divide-line border-y border-line text-[14px]">
            {[
              ['Protocol', 'The same as the apps: NIP-17 messages in NIP-59 gift wraps, encrypted with NIP-44.'],
              ['Transport', 'Public Nostr relays (damus, nos.lol, primal). The relays cannot read the messages.'],
              ['Storage', 'Sealed in the browser with a non-extractable AES-GCM key.'],
              ['Privacy', 'Presence, read receipts and who may write to you are your choice.'],
            ].map(([k, v]) => (
              <div key={k} className="grid gap-1 py-3 sm:grid-cols-[110px_1fr] sm:gap-4">
                <dt className="text-muted">{k}</dt>
                <dd className="text-soft">{v}</dd>
              </div>
            ))}
          </dl>

          <h4 className="mt-8 text-[14px] font-semibold">Link the browser</h4>
          <ol className="mt-3 space-y-3">
            {LINK_STEPS.map((s, i) => (
              <li key={s} className="flex gap-3 text-[14px] leading-snug text-soft">
                <span className="grid h-6 w-6 shrink-0 place-items-center rounded-full border border-line bg-surface font-mono text-[12px] text-white">
                  {i + 1}
                </span>
                <span className="pt-0.5">{s}</span>
              </li>
            ))}
          </ol>

        </Reveal>

        <Reveal>
          <ExtensionMock logo={getAssetPath('logo.svg')} />
        </Reveal>
      </div>
    </div>
  </section>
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

// Asset matchers. Desktop follows the app's updater: a KCIKTV_…x64….zip.
const isApk = (a) => a.name.toLowerCase().endsWith('.apk');
const isDesktop = (a) => {
  const n = a.name.toLowerCase();
  return n.endsWith('.zip') && a.name.includes('KCIKTV_') && n.includes('x64');
};
const isExtension = (a) => {
  const n = a.name.toLowerCase();
  return n.endsWith('.crx') || (n.endsWith('.zip') && /(extension|chrome)/.test(n));
};

// The newest release that carries a matching asset.
const findAsset = (releases, match) => {
  for (const r of releases) {
    const asset = r.assets?.find(match);
    if (asset) return { release: r, asset };
  }
  return null;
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

const PastVersionItem = ({ release }) => {
  const apk = release.assets?.find(isApk);
  return (
    <details className="group border-t border-line first:border-t-0">
      <summary className="flex cursor-pointer list-none items-center gap-3 px-5 py-3.5 [&::-webkit-details-marker]:hidden">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="break-all font-mono text-[13px] text-white">{release.tag_name}</span>
            {release.prerelease && <span className="tag h-5 bg-surface-hi px-2 text-[10.5px] text-muted">Beta</span>}
          </div>
          <div className="mt-0.5 text-[12px] text-muted">
            {formatDate(release.published_at)}
            {apk && ` · ${formatBytes(apk.size)}`}
          </div>
        </div>
        {apk && (
          <a
            href={apk.browser_download_url}
            onClick={(e) => e.stopPropagation()}
            className="btn btn-quiet hidden h-8 px-3 text-[12px] sm:inline-flex"
          >
            <DownloadSimple size={14} /> APK
          </a>
        )}
        <CaretDown size={16} className="shrink-0 text-muted transition-transform group-open:rotate-180" />
      </summary>
      <div className="border-t border-line px-5 py-4">
        {apk && (
          <a href={apk.browser_download_url} className="btn btn-quiet mb-4 h-8 px-3 text-[12px] sm:hidden">
            <DownloadSimple size={14} /> {apk.name}
          </a>
        )}
        {release.body ? <MarkdownBody>{release.body}</MarkdownBody> : <p className="text-sm text-muted">No release notes.</p>}
      </div>
    </details>
  );
};

const DownloadRow = ({ icon: Icon, name, req, found, buttonLabel, fallback, note }) => (
  <div className="grid gap-4 border-t border-line p-5 first:border-t-0 sm:p-6 md:grid-cols-[1fr_auto] md:items-center md:gap-8">
    <div className="min-w-0">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
        <Icon size={20} />
        <span className="text-[16px] font-semibold">{name}</span>
        <span className="text-[13px] text-muted">{req}</span>
      </div>
      {found ? (
        <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1 text-[13px] text-muted">
          <span className="break-all font-mono text-white">{found.release.tag_name}</span>
          {found.release.prerelease && <span className="tag h-5 bg-surface-hi px-2 text-[10.5px]">Beta</span>}
          <span>{formatDate(found.release.published_at)}</span>
          {formatBytes(found.asset.size) && <span>{formatBytes(found.asset.size)}</span>}
        </div>
      ) : (
        fallback && <p className="mt-2 text-[13px] text-muted">{fallback}</p>
      )}
      {note && <p className="mt-2 text-[13px] leading-relaxed text-muted">{note}</p>}
    </div>
    <div className="flex flex-wrap gap-2 md:justify-end">
      {found ? (
        <a href={found.asset.browser_download_url} className="btn btn-brand">
          <DownloadSimple size={17} weight="bold" /> {buttonLabel}
        </a>
      ) : (
        <a href={RELEASES_URL} target="_blank" rel="noreferrer" className="btn btn-quiet">
          Releases page <ArrowUpRight size={15} />
        </a>
      )}
    </div>
  </div>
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

  const latestRelease = releases[0];
  const pastReleases = releases.slice(1);
  const android = findAsset(releases, isApk);
  const desktop = findAsset(releases, isDesktop);
  const extension = findAsset(releases, isExtension);

  return (
    <section id="download" className="scroll-mt-14 border-t border-line py-20 sm:py-24">
      <div className="mx-auto max-w-4xl px-5 sm:px-6">
        <SectionHead eyebrow="Download" icon={DownloadSimple} title="Get KCIKTV">
          <p>Every build comes from the project&apos;s GitHub releases.</p>
        </SectionHead>

        <Reveal className="mt-10">
          {loading ? (
            <div className="panel flex items-center gap-3 p-6 text-sm text-muted">
              <span className="h-4 w-4 animate-spin rounded-full border-2 border-white/20 border-t-white" />
              Loading releases…
            </div>
          ) : (
            <>
              {error && <p className="mb-4 text-sm text-[#FF8A80]">{error}</p>}
              <div className="panel overflow-hidden">
                <DownloadRow
                  icon={AndroidLogo}
                  name="Android"
                  req="Phone, tablet, TV · Android 6.0+"
                  found={android}
                  buttonLabel="Download APK"
                  fallback="No APK found in the releases."
                  note="Allow installs from your browser or file manager when Android asks. Later updates install from inside the app."
                />
                <DownloadRow
                  icon={WindowsLogo}
                  name="Desktop for Windows"
                  req="x64 · portable"
                  found={desktop}
                  buttonLabel="Download zip"
                  fallback="No Windows build is attached to a release yet. Watch the releases page, or build it from the source."
                  note={desktop ? 'Unzip and run kciktv.exe. The app checks GitHub for updates and can install them.' : null}
                />
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1 border-t border-line px-5 py-4 text-[13px] text-muted sm:px-6">
                  <AppleLogo size={18} weight="fill" className="text-white" />
                  <LinuxLogo size={18} weight="fill" className="text-white" />
                  <span className="font-semibold text-white">Desktop for macOS and Linux</span>
                  <span>In progress. Builds will show up here when they are ready.</span>
                </div>
                <DownloadRow
                  icon={GoogleChromeLogo}
                  name="Chrome extension"
                  req="Chrome 116+"
                  found={extension}
                  buttonLabel="Download zip"
                  fallback="No extension build is attached to a release yet. Build it from extension/chrome in the source."
                  note="Load it in chrome://extensions with Developer mode on: Load unpacked, then pick the folder."
                />
              </div>
            </>
          )}
        </Reveal>

        {latestRelease?.body && (
          <Reveal className="mt-10">
            <div className="flex items-baseline justify-between gap-4">
              <h3 className="text-[15px] font-semibold">What&apos;s new</h3>
              <span className="truncate font-mono text-[12px] text-muted">{latestRelease.tag_name}</span>
            </div>
            <div className="panel mt-3 max-h-80 overflow-y-auto p-5">
              <MarkdownBody>{latestRelease.body}</MarkdownBody>
            </div>
          </Reveal>
        )}

        {pastReleases.length > 0 && (
          <Reveal className="mt-8">
            <details className="group/past">
              <summary className="flex cursor-pointer list-none items-center gap-2 text-sm text-muted transition-colors hover:text-white [&::-webkit-details-marker]:hidden">
                Previous versions ({pastReleases.length})
                <CaretDown size={15} className="transition-transform group-open/past:rotate-180" />
              </summary>
              <div className="panel mt-4 overflow-hidden">
                {pastReleases.map((r) => <PastVersionItem key={r.id} release={r} />)}
              </div>
            </details>
          </Reveal>
        )}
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
  <footer className="border-t border-line">
    <div className="mx-auto max-w-6xl px-5 py-14 sm:px-6">
      <div className="grid grid-cols-2 gap-10 sm:grid-cols-[1.4fr_1fr_1fr]">
        <div className="col-span-2 sm:col-span-1">
          <div className="flex items-center gap-2.5">
            <img src={getAssetPath('logo.svg')} alt="" className="h-7 w-7" />
            <Wordmark className="text-[17px]" />
          </div>
          <p className="mt-4 max-w-sm text-sm leading-relaxed text-muted">
            An unofficial, open-source Kick client for Android, desktop and Chrome. MIT licensed.
          </p>
          <a href={SPONSOR_URL} target="_blank" rel="noreferrer" className="btn btn-quiet mt-5 h-9 px-4">
            <Heart size={16} /> Sponsor on GitHub
          </a>
        </div>
        <div>
          <h4 className="text-[13px] font-semibold">Apps</h4>
          <ul className="mt-4 space-y-2.5 text-sm">
            <li><FooterLink href="#android">Android</FooterLink></li>
            <li><FooterLink href="#desktop">Desktop</FooterLink></li>
            <li><FooterLink href="#extension">Chrome extension</FooterLink></li>
            <li><FooterLink href="#download">Download</FooterLink></li>
          </ul>
        </div>
        <div>
          <h4 className="text-[13px] font-semibold">Project</h4>
          <ul className="mt-4 space-y-2.5 text-sm">
            <li><FooterLink href={GITHUB_REPO} external>GitHub</FooterLink></li>
            <li><FooterLink href={`${GITHUB_REPO}/issues`} external>Report an issue</FooterLink></li>
            <li><FooterLink href={SPONSOR_URL} external>Sponsor</FooterLink></li>
            <li><FooterLink href="#/privacy">Privacy policy</FooterLink></li>
          </ul>
        </div>
      </div>

      <div className="mt-12 border-t border-line pt-6 text-[12.5px] leading-relaxed text-muted">
        <p>
          KCIKTV is an independent project. It is not affiliated with, authorized by or endorsed by Kick.com, Blerp or
          any other service it connects to. All trademarks belong to their owners and are used only to name those
          services. The apps host no content and come as is, without warranty.
        </p>
        <p className="mt-3">Made by xacnio.</p>
      </div>
    </div>
  </footer>
);

/* ---------- app ---------- */

const useHash = () => {
  const [hash, setHash] = useState(() => window.location.hash);
  useEffect(() => {
    const on = () => setHash(window.location.hash);
    window.addEventListener('hashchange', on);
    return () => window.removeEventListener('hashchange', on);
  }, []);
  return hash;
};

function App() {
  const hash = useHash();
  const isPrivacy = hash.startsWith('#/privacy');
  const wasPrivacy = useRef(isPrivacy);

  useEffect(() => {
    if (isPrivacy) {
      document.title = 'Privacy policy · KCIKTV';
      window.scrollTo(0, 0);
    } else {
      document.title = 'KCIKTV: unofficial Kick client for Android, desktop and Chrome';
      // Coming back from the privacy view: the target section only exists now.
      if (wasPrivacy.current) {
        const target = hash.length > 1 && document.getElementById(hash.slice(1));
        if (target) target.scrollIntoView();
        else window.scrollTo(0, 0);
      }
    }
    wasPrivacy.current = isPrivacy;
  }, [isPrivacy, hash]);

  return (
    <div className="min-h-screen bg-page text-white">
      <Navbar />
      {isPrivacy ? (
        <Privacy assetPath={getAssetPath} sourceUrl={POLICY_SOURCE} />
      ) : (
        <main>
          <Hero />
          <AndroidSection />
          <DesktopSection />
          <ExtensionSection />
          <DownloadSection />
        </main>
      )}
      <Footer />
    </div>
  );
}

export default App;
