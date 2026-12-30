import React, { useLayoutEffect, useRef, useState } from 'react';
import {
  House, Compass, Heart, ChatsCircle, Gift, MagnifyingGlass, Bell, Minus, Square, X, CaretLeft, CaretRight, Pause,
  SpeakerHigh, ClosedCaptioning, PictureInPicture, CornersOut, SealCheck, Scissors, DotsThree, Users, PushPin, Smiley,
  WifiHigh, BatteryFull, CellSignalFull, LockSimple, Check, Hexagon, PaperPlaneRight, At, Clock, Prohibit, Trash,
} from '@phosphor-icons/react';

// Mocks of the current apps, drawn from their design tokens (apps/desktop/src/ui/theme.rs, the Android
// glass drawables). Every name and picture is made up: the "pictures" are gradients, not screenshots.

/** Draws `children` at a fixed design size and scales it down to the container's width. */
export const Scaled = ({ width, height, className = '', children }) => {
  const ref = useRef(null);
  const [scale, setScale] = useState(1);
  useLayoutEffect(() => {
    const node = ref.current;
    if (!node) return undefined;
    const fit = () => setScale(Math.min(1, node.clientWidth / width));
    fit();
    if (typeof ResizeObserver === 'undefined') return undefined;
    const ro = new ResizeObserver(fit);
    ro.observe(node);
    return () => ro.disconnect();
  }, [width]);
  return (
    <div ref={ref} className={`relative ${className}`} style={{ height: height * scale }} aria-hidden="true">
      {/* Absolute, so the design size never widens the layout. */}
      <div className="absolute left-0 top-0" style={{ width, height, transform: `scale(${scale})`, transformOrigin: 'top left' }}>
        {children}
      </div>
    </div>
  );
};

// Stand-ins for stream pictures.
export const PIC = {
  dusk: 'radial-gradient(70% 60% at 72% 88%, #ff9a4a 0%, transparent 62%), linear-gradient(180deg, #172447 0%, #5b2a63 58%, #c4553f 100%)',
  neon: 'radial-gradient(60% 60% at 25% 30%, #7b4dff 0%, transparent 62%), radial-gradient(55% 55% at 80% 75%, #ff3d8b 0%, transparent 60%), #120d24',
  forest: 'radial-gradient(80% 60% at 30% 20%, rgba(214,232,109,.4) 0%, transparent 60%), linear-gradient(165deg, #0e3b2c 0%, #1e6a4c 55%, #0b1f17 100%)',
  ice: 'radial-gradient(70% 60% at 60% 30%, #bfe8f5 0%, transparent 58%), linear-gradient(175deg, #0c2636 0%, #2a7593 60%, #0a1820 100%)',
  ember: 'radial-gradient(70% 60% at 50% 85%, #ff6a2b 0%, transparent 62%), linear-gradient(180deg, #160c08 0%, #3b1a0f 100%)',
  slate: 'radial-gradient(70% 70% at 30% 30%, #6c7a92 0%, transparent 62%), linear-gradient(160deg, #1b2130, #0b0d12)',
  gold: 'radial-gradient(70% 60% at 70% 30%, #ffd36b 0%, transparent 58%), linear-gradient(170deg, #3a2a0c, #120c04)',
  berry: 'radial-gradient(65% 60% at 35% 35%, #ff6fae 0%, transparent 60%), linear-gradient(160deg, #3a0f2a, #12050d)',
};

const CHANNELS = [
  { name: 'kaanplays', cat: 'GTA V', viewers: '21.4K', pic: 'dusk', live: true },
  { name: 'nightowl', cat: 'Just Chatting', viewers: '12.1K', pic: 'neon', live: true },
  { name: 'pixelrun', cat: 'Counter-Strike 2', viewers: '8.3K', pic: 'ember', live: true },
  { name: 'mira.draws', cat: 'Art', viewers: '3.2K', pic: 'forest', live: true },
  { name: 'solace', cat: 'Music', viewers: '940', pic: 'ice', live: true },
  { name: 'tobi', cat: 'IRL', pic: 'slate' },
  { name: 'vexa', cat: 'Valorant', pic: 'gold' },
];

const CHAT = [
  { name: 'deniz_k', color: '#60A5FA', badges: ['#53FC18'], text: 'that smoke was perfect' },
  { name: 'Rook', color: '#F472B6', text: 'left route again? 😅' },
  { name: 'arda', color: '#FBBF24', badges: ['#A78BFA', '#53FC18'], text: 'GG 🔥🔥' },
  { name: 'mods_bot', color: '#53FC18', badges: ['#22C55E'], text: 'Clip saved: "the last circle"' },
  { name: 'luna', color: '#C084FC', text: '@you did you see that?', mention: true },
  { name: 'cem', color: '#38BDF8', text: 'first time here, chat is so fast' },
  { name: 'Nox', color: '#FB923C', badges: ['#F59E0B'], text: 'gifted 5 subs!', gift: true },
  { name: 'eda', color: '#4ADE80', text: 'captions are actually good lol' },
  { name: 'Kyro', color: '#F87171', text: 'what sens do you use' },
];

export const Avatar = ({ pic, name, size = 28, live, className = '' }) => (
  <span
    className={`relative grid shrink-0 place-items-center rounded-full font-semibold text-white/90 ${className}`}
    style={{
      width: size,
      height: size,
      background: PIC[pic],
      fontSize: size * 0.4,
      boxShadow: live ? `0 0 0 2px var(--base), 0 0 0 ${size > 34 ? 4 : 3.5}px var(--brand)` : undefined,
    }}
  >
    {name[0].toUpperCase()}
  </span>
);

/** A sunset scene for the main player, flat shapes only. */
const Scene = () => (
  <svg viewBox="0 0 640 360" preserveAspectRatio="xMidYMid slice" className="absolute inset-0 h-full w-full">
    <defs>
      <linearGradient id="sky" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" stopColor="#141d3d" />
        <stop offset="0.55" stopColor="#5a2b62" />
        <stop offset="1" stopColor="#e0703f" />
      </linearGradient>
      <radialGradient id="sun" cx="0.5" cy="0.5" r="0.5">
        <stop offset="0" stopColor="#ffd9a0" />
        <stop offset="0.45" stopColor="#ff9a4a" stopOpacity="0.9" />
        <stop offset="1" stopColor="#ff9a4a" stopOpacity="0" />
      </radialGradient>
    </defs>
    <rect width="640" height="360" fill="url(#sky)" />
    <circle cx="430" cy="232" r="120" fill="url(#sun)" />
    <path d="M0 238 L70 196 L130 222 L210 168 L290 214 L350 186 L430 226 L520 178 L640 220 L640 360 L0 360 Z" fill="#3b2150" />
    <path d="M0 278 L90 246 L180 270 L260 238 L360 272 L470 248 L560 270 L640 252 L640 360 L0 360 Z" fill="#221331" />
    <path d="M0 360 L250 300 L390 300 L640 360 Z" fill="#120a1b" />
    <path d="M316 300 L324 300 L330 360 L310 360 Z" fill="#f2c76e" opacity="0.5" />
    {[[96, 262, 34], [128, 270, 26], [548, 258, 38], [584, 266, 28]].map(([x, y, h]) => (
      <path key={x} d={`M${x} ${y} l-10 ${h} h20 z`} fill="#0d0714" />
    ))}
  </svg>
);

const LiveBadge = ({ className = '' }) => (
  <span className={`inline-flex h-[20px] items-center gap-1 rounded-[6px] px-1.5 text-[10.5px] font-bold uppercase tracking-wide text-white ${className}`} style={{ background: 'var(--live)' }}>
    Live
  </span>
);

const NavItem = ({ icon: Icon, label, active, badge }) => (
  <div className={`flex h-9 items-center gap-3 rounded-[10px] px-3 text-[13px] ${active ? 'bg-white/[0.08] text-white' : 'text-white/70'}`}>
    <Icon size={17} weight={active ? 'fill' : 'regular'} className={active ? 'text-brand' : ''} />
    <span className="flex-1">{label}</span>
    {badge && <span className="grid h-[18px] min-w-[18px] place-items-center rounded-full bg-brand px-1 text-[10.5px] font-bold text-brand-ink">{badge}</span>}
  </div>
);

const TitleBar = () => (
  <div className="relative z-10 flex h-11 shrink-0 items-center gap-3 border-b border-white/[0.06] bg-white/[0.035] pl-4 pr-2">
    <img src={`${import.meta.env.BASE_URL}logo.svg`} alt="" className="h-[18px] w-[18px] rounded-[4px]" />
    <div className="flex gap-1 text-white/45">
      <CaretLeft size={15} />
      <CaretRight size={15} />
    </div>
    <div className="field mx-auto flex h-[30px] w-[360px] items-center gap-2 rounded-full px-3 text-[12px] text-white/40">
      <MagnifyingGlass size={14} />
      Search channels and categories
    </div>
    <span className="glass flex h-[28px] items-center gap-1.5 rounded-full px-3 text-[11.5px] font-medium text-white/85">
      <Gift size={14} weight="fill" className="text-brand" /> Daily reward
    </span>
    <Bell size={17} className="text-white/60" />
    <Avatar pic="berry" name="you" size={24} />
    <div className="ml-1 flex items-center gap-4 pl-2 pr-2 text-white/45">
      <Minus size={13} />
      <Square size={11} />
      <X size={13} />
    </div>
  </div>
);

const Sidebar = () => (
  <div className="flex w-[220px] shrink-0 flex-col gap-0.5 border-r border-white/[0.06] bg-white/[0.03] p-2.5">
    <NavItem icon={House} label="Home" />
    <NavItem icon={Compass} label="Browse" />
    <NavItem icon={Heart} label="Following" active />
    <NavItem icon={ChatsCircle} label="Chats" badge="3" />
    <div className="mx-2 my-2.5 h-px bg-white/[0.06]" />
    <div className="px-3 pb-1.5 text-[10.5px] font-semibold uppercase tracking-[0.08em] text-white/40">Followed channels</div>
    {CHANNELS.map((c) => (
      <div key={c.name} className={`flex h-[42px] items-center gap-2.5 rounded-[10px] px-2.5 ${c.name === 'kaanplays' ? 'bg-white/[0.06]' : ''}`}>
        <Avatar pic={c.pic} name={c.name} size={28} live={c.live} className={c.live ? '' : 'opacity-50'} />
        <div className="min-w-0 flex-1 leading-tight">
          <div className={`truncate text-[12.5px] font-semibold ${c.live ? 'text-white' : 'text-white/45'}`}>{c.name}</div>
          <div className="truncate text-[11px] text-white/45">{c.live ? c.cat : 'Offline'}</div>
        </div>
        {c.live && (
          <span className="flex items-center gap-1 text-[11px] text-white/70">
            <span className="h-1.5 w-1.5 rounded-full" style={{ background: 'var(--live)' }} />
            {c.viewers}
          </span>
        )}
      </div>
    ))}
  </div>
);

const Player = () => (
  <div className="relative aspect-video w-full overflow-hidden rounded-[12px] bg-black">
    <Scene />
    <div className="absolute left-3 top-3 flex items-center gap-2">
      <LiveBadge />
      <span className="flex h-[20px] items-center gap-1 rounded-[6px] bg-black/55 px-1.5 text-[11px] font-medium text-white">
        <Users size={12} weight="bold" /> 21,412
      </span>
    </div>
    <div className="absolute inset-x-0 bottom-[66px] flex justify-center">
      <span className="rounded-[6px] bg-black/70 px-3 py-1 text-[16px] font-medium text-white">
        Wait for the smoke, then we take the left route.
      </span>
    </div>
    <div className="float absolute inset-x-3 bottom-3 flex h-[42px] items-center gap-3.5 rounded-[12px] px-3.5 text-white">
      <Pause size={17} weight="fill" />
      <SpeakerHigh size={17} />
      <span className="h-[3px] w-16 rounded-full bg-white/25"><span className="block h-full w-2/3 rounded-full bg-white" /></span>
      <span className="flex items-center gap-1.5 text-[11.5px] font-semibold">
        <span className="live-dot h-1.5 w-1.5 rounded-full" style={{ background: 'var(--live)' }} /> LIVE
      </span>
      <span className="text-[11px] text-white/50">1.4 s behind</span>
      <span className="ml-auto" />
      <ClosedCaptioning size={18} weight="fill" className="text-brand" />
      <span className="rounded-[6px] bg-white/10 px-1.5 py-0.5 text-[10.5px] font-semibold">1080p60</span>
      <Scissors size={16} />
      <PictureInPicture size={17} />
      <CornersOut size={17} />
    </div>
  </div>
);

const ChannelRow = () => (
  <div className="mt-3.5 flex items-center gap-3">
    <Avatar pic="dusk" name="kaanplays" size={42} live />
    <div className="min-w-0 flex-1">
      <div className="flex items-center gap-1.5 text-[14.5px] font-semibold">
        kaanplays <SealCheck size={15} weight="fill" className="text-brand" />
      </div>
      <div className="truncate text-[12.5px] text-white/75">Sunset ranked, road to the top 100 · !schedule</div>
      <div className="mt-1.5 flex gap-1.5">
        {['GTA V', 'English', 'Roleplay'].map((t) => (
          <span key={t} className="rounded-full bg-white/[0.07] px-2 py-0.5 text-[10.5px] text-white/70">{t}</span>
        ))}
      </div>
    </div>
    <span className="btn btn-quiet h-[32px] px-3.5 text-[12px]"><Scissors size={14} /> Clip</span>
    <span className="btn btn-brand h-[32px] px-4 text-[12px]"><Heart size={14} weight="fill" /> Following</span>
    <DotsThree size={20} className="text-white/55" />
  </div>
);

const PAST = [
  { title: 'Night ranked, the last circle', pic: 'ember', len: '4:12:08', when: 'Yesterday' },
  { title: 'Chill drive and your questions', pic: 'ice', len: '2:47:31', when: '2 days ago' },
  { title: 'New map first look', pic: 'gold', len: '5:03:55', when: '4 days ago' },
];

const PastBroadcasts = () => (
  <div className="mt-5">
    <div className="mb-2.5 flex items-center justify-between">
      <span className="text-[13px] font-semibold">Past broadcasts</span>
      <span className="text-[11.5px] text-white/50">See all</span>
    </div>
    <div className="grid grid-cols-3 gap-3">
      {PAST.map((v) => (
        <div key={v.title}>
          <div className="relative aspect-video overflow-hidden rounded-[10px]" style={{ background: PIC[v.pic] }}>
            <span className="absolute bottom-1.5 right-1.5 rounded-[5px] bg-black/65 px-1.5 py-px text-[10px] font-semibold">{v.len}</span>
          </div>
          <div className="mt-1.5 truncate text-[12px] font-semibold">{v.title}</div>
          <div className="text-[10.5px] text-white/45">{v.when}</div>
        </div>
      ))}
    </div>
  </div>
);

const Badge = ({ color }) => <span className="inline-block h-[13px] w-[13px] shrink-0 rounded-[3px]" style={{ background: color }} />;

const ChatLine = ({ m, size = 12.5 }) => (
  <div
    className={`rounded-[8px] px-2 py-[5px] leading-snug ${m.mention ? 'border-l-2 border-brand bg-[var(--brand-soft)]' : ''} ${m.gift ? 'bg-white/[0.05]' : ''}`}
    style={{ fontSize: size }}
  >
    <span className="mr-1 inline-flex translate-y-[2px] gap-[3px]">{m.badges?.map((b, i) => <Badge key={i} color={b} />)}</span>
    <span className="font-semibold" style={{ color: m.color }}>{m.name}</span>
    <span className="text-white/90">: {m.text}</span>
  </div>
);

const ChatPanel = () => (
  <div className="glass m-3 ml-0 flex w-[300px] shrink-0 flex-col rounded-[18px]">
    <div className="flex h-11 items-center justify-between border-b border-white/[0.06] px-4">
      <span className="text-[13px] font-semibold">Chat</span>
      <span className="flex items-center gap-3 text-white/55">
        <Users size={16} />
        <DotsThree size={18} />
      </span>
    </div>
    <div className="glass mx-2.5 mt-2.5 flex items-start gap-2 rounded-[12px] p-2.5 text-[11.5px] leading-snug">
      <PushPin size={14} weight="fill" className="mt-px shrink-0 text-brand" />
      <span className="text-white/85"><b className="font-semibold text-white">kaanplays</b>: Giveaway at 500 subs. Type !join to enter.</span>
    </div>
    <div className="flex-1 space-y-0.5 overflow-hidden px-1.5 pt-2">
      {CHAT.map((m) => <ChatLine key={m.name} m={m} />)}
    </div>
    <div className="p-2.5">
      <div className="field flex h-[36px] items-center gap-2 rounded-full pl-3.5 pr-2 text-[12px] text-white/40">
        <span className="flex-1">Send a message</span>
        <Smiley size={17} className="text-white/55" />
      </div>
      <div className="mt-2 flex items-center justify-between px-1 text-[11px] text-white/55">
        <span className="flex items-center gap-1"><Hexagon size={13} weight="fill" className="text-brand" /> 1,240</span>
        <span className="btn btn-brand h-[26px] px-3 text-[11px]">Chat</span>
      </div>
    </div>
  </div>
);

/** The desktop app's watch page, 1180 × 720 at scale 1. */
export const DesktopWindow = ({ className = '' }) => (
  <Scaled width={1180} height={720} className={className}>
    <div className="relative flex h-[720px] w-[1180px] flex-col overflow-hidden rounded-[18px] border border-white/[0.12] bg-[var(--base)] text-white shadow-[0_40px_120px_-20px_rgba(0,0,0,.8)]">
      {/* The page picture, blurred and darkened behind everything, as the app does. */}
      <div className="absolute inset-0 scale-110 opacity-[0.5] blur-[60px] saturate-[0.6]" style={{ background: PIC.dusk }} />
      <div className="absolute inset-0 bg-black/45" />
      <TitleBar />
      <div className="relative flex min-h-0 flex-1">
        <Sidebar />
        <div className="min-w-0 flex-1 p-3.5">
          <Player />
          <ChannelRow />
          <PastBroadcasts />
        </div>
        <ChatPanel />
      </div>
    </div>
  </Scaled>
);

/* ---------- desktop: chats page ---------- */

const ROOMS = [
  { name: 'kaanplays', pic: 'dusk', last: 'luna: @you did you see that?', time: 'now', unread: 12, mention: true, live: true },
  { name: 'nightowl', pic: 'neon', last: 'okay chat, one more round', time: '1m', unread: 4, live: true },
  { name: 'mira.draws', pic: 'forest', last: 'mods_bot: Timer: 10 min left', time: '3m', live: true },
  { name: 'Deniz', pic: 'ice', last: 'see you tonight', time: '12m', lock: true },
  { name: 'pixelrun', pic: 'ember', last: 'GG everyone', time: '1h' },
];

/** The desktop Chats page: every followed chat in one list, like a messenger. 900 × 560 at scale 1. */
export const DesktopChats = ({ className = '' }) => (
  <Scaled width={900} height={560} className={className}>
    <div className="relative flex h-[560px] w-[900px] overflow-hidden rounded-[18px] border border-white/[0.12] bg-[var(--base)] text-white shadow-[0_30px_90px_-20px_rgba(0,0,0,.8)]">
      <div className="absolute inset-0 opacity-50 blur-[60px]" style={{ background: PIC.neon }} />
      <div className="absolute inset-0 bg-black/55" />
      <div className="relative flex w-[300px] shrink-0 flex-col border-r border-white/[0.06] bg-white/[0.03] p-3">
        <div className="flex items-center justify-between px-1.5 pb-3 pt-1">
          <span className="text-[16px] font-semibold">Chats</span>
          <span className="flex items-center gap-1 rounded-full bg-[var(--brand-soft)] px-2 py-0.5 text-[11px] font-semibold text-brand"><At size={12} weight="bold" /> 2</span>
        </div>
        <div className="field mb-2 flex h-[32px] items-center gap-2 rounded-full px-3 text-[12px] text-white/40">
          <MagnifyingGlass size={14} /> Find a chat
        </div>
        {ROOMS.map((r, i) => (
          <div key={r.name} className={`flex items-center gap-3 rounded-[12px] px-2.5 py-2.5 ${i === 0 ? 'bg-white/[0.08]' : ''}`}>
            <Avatar pic={r.pic} name={r.name} size={38} live={r.live} />
            <div className="min-w-0 flex-1 leading-tight">
              <div className="flex items-center gap-1.5 text-[13px] font-semibold">
                {r.lock && <LockSimple size={12} weight="fill" className="text-brand" />}
                {r.name}
                <span className="ml-auto text-[10.5px] font-normal text-white/40">{r.time}</span>
              </div>
              <div className="mt-1 flex items-center gap-2">
                <span className="min-w-0 flex-1 truncate text-[11.5px] text-white/55">{r.last}</span>
                {r.unread && (
                  <span className={`grid h-[18px] min-w-[18px] place-items-center rounded-full px-1 text-[10px] font-bold ${r.mention ? 'bg-brand text-brand-ink' : 'bg-white/15 text-white'}`}>
                    {r.unread}
                  </span>
                )}
              </div>
            </div>
          </div>
        ))}
      </div>
      <div className="relative flex min-w-0 flex-1 flex-col">
        <div className="flex h-[58px] items-center gap-3 border-b border-white/[0.06] px-4">
          <Avatar pic="dusk" name="kaanplays" size={32} live />
          <div className="leading-tight">
            <div className="text-[13.5px] font-semibold">kaanplays</div>
            <div className="text-[11px] text-white/50">GTA V · 21.4K watching</div>
          </div>
          <span className="btn btn-quiet ml-auto h-[30px] px-3 text-[11.5px]">Watch</span>
          <span className="btn btn-quiet h-[30px] px-3 text-[11.5px]">Pop out</span>
        </div>
        <div className="flex-1 space-y-0.5 overflow-hidden px-3 pt-3">
          {CHAT.concat(CHAT.slice(0, 3)).map((m, i) => <ChatLine key={i} m={m} size={13} />)}
        </div>
        <div className="p-3">
          <div className="field flex h-[38px] items-center gap-2 rounded-full pl-4 pr-2 text-[12.5px] text-white/40">
            <span className="flex-1">Send a message</span>
            <Smiley size={18} className="text-white/55" />
          </div>
        </div>
      </div>
    </div>
  </Scaled>
);

/* ---------- Android ---------- */

const PhoneFrame = ({ children }) => (
  <div className="relative h-[640px] w-[300px] rounded-[46px] border-[9px] border-[#17181b] bg-[#0B0B0B] shadow-[0_40px_100px_-20px_rgba(0,0,0,.85)] ring-1 ring-white/10">
    <div className="absolute left-1/2 top-[9px] z-30 h-[18px] w-[18px] -translate-x-1/2 rounded-full bg-black ring-1 ring-white/10" />
    <div className="relative h-full w-full overflow-hidden rounded-[37px] text-white">{children}</div>
  </div>
);

const StatusBar = () => (
  <div className="relative z-20 flex h-[34px] items-center justify-between px-6 pt-1 text-[11.5px] font-semibold">
    <span>9:41</span>
    <span className="flex items-center gap-1">
      <CellSignalFull size={13} weight="fill" />
      <WifiHigh size={13} weight="bold" />
      <BatteryFull size={16} weight="fill" />
    </span>
  </div>
);

const MiniWordmark = () => (
  <span className="font-display text-[17px] leading-none text-brand">
    <span className="inline-block -scale-x-100">K</span>CIKTV
  </span>
);

const BottomNav = ({ active = 0 }) => (
  <div className="absolute inset-x-3.5 bottom-3.5 z-20 flex h-[54px] items-center justify-around rounded-[20px] border border-[#333] bg-black/70 backdrop-blur-xl">
    {[House, Compass, Heart, ChatsCircle].map((Icon, i) => (
      <span key={i} className={`grid h-[38px] w-[54px] place-items-center rounded-[20px] ${i === active ? 'bg-[#53FC1820] text-brand' : 'text-white/60'}`}>
        <Icon size={21} weight={i === active ? 'fill' : 'regular'} />
      </span>
    ))}
    <Avatar pic="berry" name="you" size={24} />
  </div>
);

const SectionTitle = ({ children }) => (
  <div className="flex items-center justify-between px-4 pb-2 pt-4">
    <span className="text-[14px] font-bold">{children}</span>
    <span className="text-[11px] font-medium text-brand">See all</span>
  </div>
);

/** The Android app's Home, 300 × 640 at scale 1. */
export const PhoneHome = () => (
  <PhoneFrame>
    <StatusBar />
    <div className="flex h-[44px] items-center justify-between px-4">
      <MiniWordmark />
      <span className="flex items-center gap-3 text-white/80">
        <MagnifyingGlass size={19} />
        <Bell size={19} />
      </span>
    </div>
    <div className="relative mx-4 mt-1 h-[150px] overflow-hidden rounded-[16px]" style={{ background: PIC.neon }}>
      <div className="absolute inset-0 bg-gradient-to-t from-black/85 via-black/10 to-transparent" />
      <div className="absolute left-2.5 top-2.5 flex items-center gap-1.5">
        <span className="rounded-[6px] px-1.5 py-[3px] text-[9.5px] font-bold text-white" style={{ background: '#E9113C' }}>LIVE</span>
        <span className="rounded-[6px] bg-black/55 px-1.5 py-[3px] text-[9.5px] font-semibold">12.1K</span>
      </div>
      <div className="absolute inset-x-3 bottom-2.5 flex items-center gap-2">
        <Avatar pic="neon" name="nightowl" size={30} live />
        <div className="min-w-0 leading-tight">
          <div className="text-[12.5px] font-bold">nightowl</div>
          <div className="truncate text-[10.5px] text-white/75">late night talk, your questions</div>
        </div>
      </div>
    </div>
    <SectionTitle>Live now</SectionTitle>
    <div className="flex gap-3 overflow-hidden px-4">
      {CHANNELS.slice(0, 5).map((c) => (
        <div key={c.name} className="flex w-[48px] shrink-0 flex-col items-center gap-1.5">
          <Avatar pic={c.pic} name={c.name} size={44} live />
          <span className="w-full truncate text-center text-[9.5px] text-white/70">{c.name}</span>
        </div>
      ))}
    </div>
    <SectionTitle>Following</SectionTitle>
    {CHANNELS.slice(2, 4).map((c) => (
      <div key={c.name} className="flex gap-2.5 px-4 pb-2.5">
        <div className="relative h-[60px] w-[106px] shrink-0 overflow-hidden rounded-[10px]" style={{ background: PIC[c.pic] }}>
          <span className="absolute left-1 top-1 rounded-[4px] px-1 py-px text-[8px] font-bold" style={{ background: '#E9113C' }}>LIVE</span>
          <span className="absolute bottom-1 left-1 rounded-[4px] bg-black/60 px-1 py-px text-[8px] font-semibold">{c.viewers}</span>
        </div>
        <div className="min-w-0 flex-1 leading-tight">
          <div className="text-[12px] font-bold">{c.name}</div>
          <div className="mt-0.5 line-clamp-2 text-[10.5px] text-white/65">{c.name === 'pixelrun' ? 'Faceit level 10 grind, road to 3000' : 'Painting a forest from scratch'}</div>
          <div className="mt-0.5 text-[10px] text-white/45">{c.cat}</div>
        </div>
      </div>
    ))}
    <SectionTitle>Top categories</SectionTitle>
    <div className="flex gap-2.5 overflow-hidden px-4">
      {[['GTA V', 'dusk'], ['Just Chatting', 'berry'], ['Counter-Strike 2', 'ember'], ['Music', 'ice']].map(([n, p]) => (
        <div key={n} className="w-[78px] shrink-0">
          <div className="h-[104px] rounded-[10px]" style={{ background: PIC[p] }} />
          <div className="mt-1 truncate text-[10px] font-semibold">{n}</div>
        </div>
      ))}
    </div>
    <BottomNav />
  </PhoneFrame>
);

/** The Android app's player with chat, 300 × 640 at scale 1. */
export const PhoneWatch = () => (
  <PhoneFrame>
    <div className="relative h-[34px] bg-black"><StatusBar /></div>
    <div className="relative aspect-video w-full overflow-hidden bg-black">
      <Scene />
      <div className="absolute left-2 top-2"><LiveBadge className="h-[17px] text-[9px]" /></div>
      <div className="absolute bottom-2 right-2 rounded-[5px] bg-black/60 px-1.5 py-0.5 text-[9px] font-semibold">1080p60</div>
    </div>
    <div className="flex items-center gap-2.5 px-3.5 py-2.5">
      <Avatar pic="dusk" name="kaanplays" size={34} live />
      <div className="min-w-0 flex-1 leading-tight">
        <div className="flex items-center gap-1 text-[12.5px] font-bold">kaanplays <SealCheck size={12} weight="fill" className="text-brand" /></div>
        <div className="truncate text-[10.5px] text-white/60">GTA V · 21.4K watching</div>
      </div>
      <span className="rounded-full bg-brand px-3 py-1.5 text-[10.5px] font-bold text-brand-ink">Follow</span>
    </div>
    <div className="mx-3 flex items-start gap-1.5 rounded-[12px] border border-white/10 bg-white/[0.05] p-2 text-[10.5px] leading-snug">
      <PushPin size={12} weight="fill" className="mt-px shrink-0 text-brand" />
      <span className="text-white/85">Giveaway at 500 subs. Type !join to enter.</span>
    </div>
    <div className="space-y-0 px-1.5 pt-1.5">
      {CHAT.map((m) => <ChatLine key={m.name} m={m} size={11} />)}
    </div>
    <div className="absolute inset-x-0 bottom-0 z-20 border-t border-white/10 bg-[#0B0B0B]/90 px-3 pb-4 pt-2.5 backdrop-blur-xl">
      <div className="flex items-center gap-2">
        <div className="flex h-[34px] flex-1 items-center rounded-full bg-white/[0.07] px-3.5 text-[11px] text-white/40">Send a message</div>
        <Smiley size={20} className="text-white/60" />
        <span className="grid h-[32px] w-[32px] place-items-center rounded-full bg-brand text-brand-ink"><PaperPlaneRight size={15} weight="fill" /></span>
      </div>
    </div>
  </PhoneFrame>
);

/* ---------- small feature visuals for the bento ---------- */

export const CaptionsVisual = () => (
  <div className="relative h-full min-h-[210px] overflow-hidden rounded-[14px]" style={{ background: PIC.ice }}>
    <div className="absolute inset-0 bg-gradient-to-t from-black/70 via-black/10 to-transparent" />
    <div className="absolute left-3 top-3 flex gap-1.5">
      <span className="float flex h-[26px] items-center gap-1.5 rounded-full px-2.5 text-[11px] font-medium"><ClosedCaptioning size={14} weight="fill" className="text-brand" /> Whisper, on this PC</span>
      <span className="float hidden h-[26px] items-center rounded-full px-2.5 text-[11px] font-medium sm:flex">TR → EN</span>
    </div>
    <div className="absolute inset-x-3 bottom-4 flex flex-col items-center gap-1.5 text-center">
      <span className="rounded-[6px] bg-black/60 px-2.5 py-0.5 text-[12px] text-white/70">Bu turda sol taraftan gidiyoruz, sis bombasını bekleyin.</span>
      <span className="rounded-[6px] bg-black/75 px-3 py-1 text-[15px] font-medium text-white">This round we go left. Wait for the smoke.</span>
    </div>
  </div>
);

export const ChatsVisual = () => (
  <div className="space-y-1.5">
    {ROOMS.slice(0, 4).map((r, i) => (
      <div key={r.name} className={`flex items-center gap-2.5 rounded-[12px] px-2.5 py-2 ${i === 0 ? 'bg-white/[0.07]' : ''}`}>
        <Avatar pic={r.pic} name={r.name} size={30} live={r.live} />
        <div className="min-w-0 flex-1 leading-tight">
          <div className="flex items-center gap-1 text-[12.5px] font-semibold">{r.lock && <LockSimple size={11} weight="fill" className="text-brand" />}{r.name}</div>
          <div className="truncate text-[11px] text-white/55">{r.last}</div>
        </div>
        {r.unread && (
          <span className={`grid h-[18px] min-w-[18px] place-items-center rounded-full px-1 text-[10px] font-bold ${r.mention ? 'bg-brand text-brand-ink' : 'bg-white/15'}`}>{r.unread}</span>
        )}
      </div>
    ))}
  </div>
);

export const LatencyVisual = () => (
  <div>
    <div className="flex items-end gap-2">
      <span className="text-[40px] font-semibold leading-none tracking-tight">1.4</span>
      <span className="pb-1 text-[14px] text-white/60">s behind live</span>
    </div>
    <div className="mt-4 flex flex-wrap gap-1.5">
      {['Auto', '1080p60', '720p', '480p', 'Audio only'].map((q, i) => (
        <span key={q} className={`rounded-full px-2.5 py-1 text-[11.5px] font-medium ${i === 1 ? 'bg-white/[0.12] text-white' : 'bg-white/[0.05] text-white/60'}`}>
          {i === 1 && <Check size={11} weight="bold" className="mr-1 inline text-brand" />}
          {q}
        </span>
      ))}
    </div>
  </div>
);

export const E2EVisual = () => (
  <div className="space-y-2 text-[12.5px]">
    <div className="max-w-[80%] rounded-[14px] rounded-bl-[4px] bg-white/[0.08] px-3 py-2">are you watching the final tonight?</div>
    <div className="ml-auto max-w-[80%] rounded-[14px] rounded-br-[4px] px-3 py-2 text-white" style={{ background: 'color-mix(in srgb, var(--brand) 22%, transparent)' }}>
      yes, from the desktop app
    </div>
    <div className="flex items-center justify-center gap-1.5 pt-1 text-[11px] text-white/50">
      <LockSimple size={12} weight="fill" className="text-brand" /> End-to-end encrypted
    </div>
  </div>
);

export const ClipVisual = () => (
  <div>
    <div className="relative flex h-[54px] gap-[3px] overflow-hidden rounded-[10px]">
      {['dusk', 'dusk', 'ember', 'ember', 'gold', 'dusk', 'berry', 'neon', 'neon', 'slate'].map((p, i) => (
        <span key={i} className="h-full flex-1" style={{ background: PIC[p] }} />
      ))}
      <span className="absolute inset-y-0 left-[28%] right-[22%] rounded-[8px] border-2 border-brand bg-[var(--brand-soft)]" />
    </div>
    <div className="mt-2.5 flex justify-between text-[11px] text-white/55">
      <span>−2:40</span>
      <span className="font-semibold text-white">0:58 clip</span>
      <span>Live</span>
    </div>
  </div>
);

export const ModVisual = () => (
  <div>
    <ChatLine m={{ name: 'spam_acc_91', color: '#F87171', text: 'FREE KICKS click here' }} size={12.5} />
    <div className="mt-2.5 flex flex-wrap gap-1.5">
      {[[Clock, 'Timeout 10m'], [Prohibit, 'Ban'], [Trash, 'Delete'], [PushPin, 'Pin']].map(([Icon, t], i) => (
        <span key={t} className={`flex items-center gap-1.5 rounded-full px-2.5 py-1 text-[11.5px] font-medium ${i === 1 ? 'bg-[#ff5a5c26] text-[#ff8a8b]' : 'bg-white/[0.07] text-white/80'}`}>
          <Icon size={13} /> {t}
        </span>
      ))}
    </div>
  </div>
);

export const RewardsVisual = () => (
  <div>
    <div className="flex gap-1.5">
      {[1, 2, 3, 4, 5, 6, 7].map((d) => (
        <div key={d} className={`grid h-[46px] flex-1 place-items-center rounded-[10px] text-[11px] font-semibold ${d < 5 ? 'bg-[var(--brand-soft)] text-brand' : d === 5 ? 'border border-brand text-white' : 'bg-white/[0.05] text-white/40'}`}>
          {d < 5 ? <Check size={15} weight="bold" /> : `D${d}`}
        </div>
      ))}
    </div>
    <div className="mt-3 flex items-center justify-between text-[12px]">
      <span className="text-white/60">4-day streak</span>
      <span className="btn btn-brand h-[28px] px-3.5 text-[11.5px]"><Gift size={14} weight="fill" /> Claim</span>
    </div>
  </div>
);
