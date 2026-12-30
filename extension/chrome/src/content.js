import { GROUPS, search as searchEmoji } from './emoji.js'
import { defaultAvatar, EMOTE_TAG, emoteUrl, plainText } from './kick.js'

// The panel on kick.com, drawn in a shadow root so the site's styles and ours never mix.
// The engine runs in the service worker; this page talks to it over a port.

import qrcode from 'qrcode-generator'

const TR = /^tr\b/i.test(navigator.language || '')
const T = TR
  ? {
      title: 'Şifreli mesajlar',
      e2e: 'Uçtan uca şifreli',
      verified: 'Doğrulandı',
      kickVerified: 'Kick hesabı doğrulandı',
      online: 'çevrimiçi',
      showPresence: 'Çevrimiçi durumumu göster',
      showPresenceDesc: 'Yalnızca açık sohbette paylaşılır. Kapalıyken sen de başkalarınınkini göremezsin.',
      readReceipts: 'Okundu bilgisi',
      readReceiptsDesc: 'Kapalıyken sen de başkalarınınkini göremezsin; "iletildi" yine görünür.',
      settings: 'Ayarlar',
      lastSeen: (t) => `son görülme ${t}`,
      justNow: 'az önce',
      notVerified: 'Doğrulanmadı',
      connecting: 'Bağlanıyor…',
      relays: (u, t) => `${u}/${t} relay bağlı`,
      linkTitle: 'Telefonunla bağla',
      linkBody:
        'Bu tarayıcı, KCIKTV uygulamandaki hesabının bağlı cihazı olur: aynı sohbetler, aynı kimlik. Anahtarın telefonundan çıkmaz.',
      linkSteps: 'Telefonda KCIKTV → Sohbetler → Şifreli mesajlar → Cihazlar → Cihaz bağla, sonra bu kodu tara.',
      linkWaiting: 'Telefonun bekleniyor…',
      thisDevice: 'Bu cihaz',
      newCode: 'Yeni kod',
      removed: 'Bu tarayıcı telefonundan kaldırıldı.',
      relink: 'Yeniden bağla',
      orNew: 'Telefonun yok mu? Kimliği bu tarayıcıda oluştur ya da başka cihazdan aktar.',
      createKey: 'Yeni anahtar oluştur',
      importKey: 'Anahtarı içe aktar',
      exportKey: 'Anahtarı dışa aktar',
      kickLogin: 'Önce kick.com’da oturum aç',
      kickNameAsk: 'Oturumun okunamadı. Kick kullanıcı adını yaz (hesabın sana ait olduğunu biyografi kodu kanıtlar):',
      kickName: 'Kick kullanıcı adın',
      exportDesc: 'Kimliğini başka bir cihaza (örneğin telefonuna) taşımak için. Kod bir parolayla şifrelenir; parolayı diğer cihazda ayrıca girersin. Uzun bir parola kullan.',
      password: 'Parola',
      passwordAgain: 'Parola (tekrar)',
      passwordShort: 'En az 10 karakter',
      passwordMismatch: 'Parolalar aynı değil',
      working: 'İşleniyor…',
      exportReady: 'Telefonda: KCIKTV → Sohbetler → Şifreli mesajlar → Cihazlar → Anahtarı içe aktar → QR tara. Sonra parolayı gir. Kodu ve parolayı asla birlikte paylaşma.',
      copy: 'Kopyala',
      copied: 'Kopyalandı',
      importDesc: 'Başka bir cihazda dışa aktarılan anahtar kodunu yapıştır ve parolasını gir. Bu tarayıcıdaki mevcut şifreli sohbetler silinir.',
      keyText: 'kciktv-key:1:… kodu',
      wrongPassword: 'Parola yanlış',
      notAKey: 'Bu geçerli bir anahtar kodu değil',
      otherAccount: 'Bu anahtar başka bir Kick hesabına ait',
      tooMany: 'Bu kimlikte çok fazla cihaz var',
      failed: 'Yapılamadı, tekrar dene',
      holderNote: 'Anahtar bu tarayıcıda. Silmeden önce dışa aktar, yoksa kimliğin kaybolur.',
      newChat: 'Kick kullanıcı adı',
      writeTo: (n) => `${n} ile yaz`,
      sendSecure: 'Şifreli mesaj',
      searching: 'Aranıyor…',
      notFound: (n) => `${n} henüz KCIKTV şifreli mesajlarını kullanmıyor`,
      noUser: 'Bu isimde bir Kick kullanıcısı yok',
      empty: 'Henüz sohbet yok',
      noMessages: 'Merhaba de. Bunu yalnızca ikiniz okuyabilirsiniz.',
      input: 'Şifreli mesaj',
      you: 'Sen: ',
      failed: 'Gönderilemedi',
      keyChanged: (n) => `${n} kullanıcısının güvenlik anahtarı değişti. Güvenlik kodunu karşılaştırmak için dokun.`,
      safety: 'Güvenlik kodu',
      safetyBody: (n) => `Bu numaraları ${n} ile yüz yüze ya da başka bir uygulamadan karşılaştır. İki tarafta da aynıysa araya kimse girmemiştir.`,
      markVerified: 'Doğrulandı olarak işaretle',
      unmarkVerified: 'Doğrulamayı kaldır',
      unlink: 'Bağlantıyı kaldır',
      unlinkConfirm: 'Bu tarayıcıdaki anahtar ve sohbetler silinsin mi?',
      linkedAs: (n) => `@${n} olarak bağlı`,
      delete: 'Sohbeti sil',
      deleteConfirm: (n) => `${n} ile olan sohbet bu tarayıcıdan silinsin mi?`,
      back: 'Geri',
      close: 'Kapat',
      minimize: 'Küçült',
      expand: 'Aç',
      settings: 'Ayarlar',
      account: 'Hesap',
      privacy: 'Gizlilik',
      whoCanWrite: 'Kimler bana yazabilir',
      policyContacts: 'Herkes, istek olarak',
      policyContactsDesc: 'Tanımadığın kişilerin mesajları isteklere düşer; kabul edersen sohbet başlar.',
      policyNobody: 'Yeni kimse',
      policyNobodyDesc: 'Sadece kabul ettiğin ya da yazdığın kişiler. Diğerlerinin mesajları atılır, istek bile olmaz.',
      msgKey: 'Mesaj anahtarı',
      msgKeyDesc: 'Tanımadığın kişiler bu 4 haneli anahtarı bilmeden sana yazamaz. Mesaj almak istediklerinle paylaş; tanıdıkların için gerekmez.',
      newKey: 'Yeni anahtar',
      keyCopied: 'Kopyalandı',
      keyNeeded: (n) => `${n} yalnızca mesaj anahtarını bilenlerden mesaj alıyor. Anahtarı girmek için tıkla.`,
      keyEnterDesc: (n) => `${n} kişisinin seninle paylaştığı 4 haneli anahtar. Mesajlarının içinde şifreli gider.`,
      keySave: 'Kaydet',
      keyForget: 'Anahtarı unut',
      cancel: 'Vazgeç',
      requestsWaiting: (n) => `${n} mesaj isteği`,
      options: 'Seçenekler',
      pin: 'Sabitle',
      unpin: 'Sabitlemeyi kaldır',
      markRead: 'Okundu olarak işaretle',
      markUnread: 'Okunmadı olarak işaretle',
      mute: 'Sessize al',
      unmute: 'Sessizden çıkar',
      mutedTill: (s) => `Sessizde · ${s}`,
      mutedAlways: 'Sessizde',
      mute8h: '8 saat',
      mute1w: '1 hafta',
      muteAlways: 'Her zaman',
      notifSound: 'Bildirim sesi',
      kickProfile: 'Kick profili',
      clearChat: 'Sohbeti temizle',
      clearTitle: 'Sohbet temizlensin mi?',
      clearDesc: (n) => `${n} ile olan bütün mesajlar bu tarayıcıdan silinir.`,
      clear: 'Temizle',
      block: 'Engelle',
      unblock: 'Engeli kaldır',
      blockTitle: (n) => `${n} engellensin mi?`,
      blockDesc: 'Engellediğin kişinin mesajları ve istekleri sana ulaşmaz. Diğer cihazlarında da geçerli olur.',
      blockedBar: 'Bu kişiyi engelledin.',
      deleteChat: 'Sohbeti sil',
      deleteTitle: 'Sohbet silinsin mi?',
      deleteDesc: (n) => `${n} ile olan sohbet bu tarayıcıdan silinir. Tekrar yazarsa mesajı istek olarak gelir.`,
      del: 'Sil',
      reply: 'Yanıtla',
      copy: 'Kopyala',
      deleteForMe: 'Benden sil',
      replyMissing: 'Mesaj artık yok',
      keyWrong: (n) => `Mesaj anahtarı yanlış, mesajın iletilmedi. ${n} hakkın kaldı. Doğrusunu girmek için tıkla.`,
      keyLocked: (n) => `Anahtar üç kez yanlış girildi: ${n} artık senden mesaj almıyor.`,
      msgKeyEnter: 'Mesaj anahtarı',
      today: 'Bugün',
      yesterday: 'Dün',
      requests: 'Mesaj istekleri',
      requestsDesc: 'Tanımadığın kişilerden. Kabul edene kadar bildirim ve okundu bilgisi gitmez.',
      accept: 'Kabul et',
      decline: 'Sil',
      unproven: 'Kick hesabı kanıtlanmadı',
      onlyVerified: 'Sadece kanıtlanmış kişiler yazabilsin',
      onlyVerifiedDesc: 'Kick biyografisinde kodu olmayan (ya da güvenlik kodunu doğrulamadığın) kişilerin mesajları isteklere düşer.',
      bioTitle: 'Kick biyografi kodun',
      bioDesc: 'Bu kodu Kick biyografine ekle: başkaları hesabın sana ait olduğunu böyle anlar. Biyografinin herhangi bir yerinde olabilir.',
      bioEdit: 'Kick’te düzenle',
      bioPresent: 'Biyografinde var ✓',
      bioMissing: 'Henüz biyografinde yok',
      emoji: 'Emoji',
      emojiSearch: 'Emoji ara (İngilizce)',
      emojiNone: 'Emoji bulunamadı',
      emojiRecentEmpty: 'Kullandığın emojiler burada görünür',
      emojiGroups: { kickGlobal: "Kick emote'ları", kickEmojis: 'Kick emojileri', recent: 'Son kullanılanlar', smileys: 'Suratlar ve duygular', people: 'İnsanlar ve vücut', nature: 'Hayvanlar ve doğa', food: 'Yiyecek ve içecek', travel: 'Seyahat ve yerler', activities: 'Etkinlikler', objects: 'Nesneler', symbols: 'Semboller', flags: 'Bayraklar' },
    }
  : {
      title: 'Encrypted messages',
      e2e: 'End-to-end encrypted',
      verified: 'Verified',
      kickVerified: 'Kick account verified',
      online: 'online',
      showPresence: "Show when I'm online",
      showPresenceDesc: "Only shared inside an open chat. When off, you don't see others' either.",
      readReceipts: 'Read receipts',
      readReceiptsDesc: "When off, you don't see others' either; \"delivered\" still shows.",
      settings: 'Settings',
      lastSeen: (t) => `last seen ${t}`,
      justNow: 'just now',
      notVerified: 'Not verified',
      connecting: 'Connecting…',
      relays: (u, t) => `${u}/${t} relays connected`,
      linkTitle: 'Link with your phone',
      linkBody:
        'This browser becomes a linked device of your account in the KCIKTV app: the same chats, the same identity. Your key never leaves your phone.',
      linkSteps: 'On your phone: KCIKTV → Chats → Encrypted messages → Devices → Link a device, then scan this code.',
      linkWaiting: 'Waiting for your phone…',
      thisDevice: 'This device',
      newCode: 'New code',
      removed: 'Your phone removed this browser.',
      relink: 'Link again',
      orNew: 'No phone? Create the identity in this browser or bring it from another device.',
      createKey: 'Create a new key',
      importKey: 'Import key',
      exportKey: 'Export key',
      kickLogin: 'Sign in on kick.com first',
      kickNameAsk: "Couldn't read your session. Type your Kick username (the bio code proves the account is yours):",
      kickName: 'Your Kick username',
      exportDesc: 'To move your identity to another device (such as your phone). The code is encrypted with a password you type again on the other device. Use a long password.',
      password: 'Password',
      passwordAgain: 'Password again',
      passwordShort: 'At least 10 characters',
      passwordMismatch: "The passwords don't match",
      working: 'Working…',
      exportReady: 'On your phone: KCIKTV → Chats → Encrypted messages → Devices → Import key → Scan QR, then type the password. Never share the code and the password together.',
      copy: 'Copy',
      copied: 'Copied',
      importDesc: "Paste a key code exported on another device and type its password. This browser's current encrypted chats go.",
      keyText: 'kciktv-key:1:… code',
      wrongPassword: 'Wrong password',
      notAKey: 'Not a valid key code',
      otherAccount: 'This key belongs to another Kick account',
      tooMany: 'This identity has too many devices',
      failed: "Couldn't do it, try again",
      holderNote: 'The key lives in this browser. Export it before deleting, or the identity is lost.',
      newChat: 'Kick username',
      writeTo: (n) => `Message ${n}`,
      sendSecure: 'Encrypted message',
      searching: 'Looking up…',
      notFound: (n) => `${n} doesn't use KCIKTV encrypted messages yet`,
      noUser: 'No Kick user with that name',
      empty: 'No conversations yet',
      noMessages: 'Say hi. Only the two of you can read this.',
      input: 'Encrypted message',
      you: 'You: ',
      failed: 'Not sent',
      keyChanged: (n) => `${n}'s security key changed. Tap to compare the safety code.`,
      safety: 'Safety code',
      safetyBody: (n) => `Compare these numbers with ${n} in person or over another app. If they are the same on both sides, no one is in between.`,
      markVerified: 'Mark as verified',
      unmarkVerified: 'Remove verification',
      unlink: 'Unlink',
      unlinkConfirm: 'Delete the key and chats in this browser?',
      linkedAs: (n) => `Linked as @${n}`,
      delete: 'Delete conversation',
      deleteConfirm: (n) => `Delete your conversation with ${n} from this browser?`,
      back: 'Back',
      close: 'Close',
      minimize: 'Minimize',
      expand: 'Open',
      settings: 'Settings',
      account: 'Account',
      privacy: 'Privacy',
      whoCanWrite: 'Who can message me',
      policyContacts: 'Everyone, as a request',
      policyContactsDesc: "Messages from people you don't know go to requests; accept one and the chat starts.",
      policyNobody: 'Nobody new',
      policyNobodyDesc: 'Only people you accepted or wrote to. Messages from anyone else are dropped, not even a request.',
      msgKey: 'Message key',
      msgKeyDesc: "People you don't know can't write to you without this 4-digit key. Share it with those you want to hear from; people you know don't need it.",
      newKey: 'New key',
      keyCopied: 'Copied',
      keyNeeded: (n) => `${n} only takes messages from people who know their message key. Click to enter it.`,
      keyEnterDesc: (n) => `The 4-digit key ${n} shared with you. It travels encrypted inside your messages.`,
      keySave: 'Save',
      keyForget: 'Forget key',
      cancel: 'Cancel',
      requestsWaiting: (n) => `${n} message request${n === 1 ? '' : 's'}`,
      options: 'Options',
      pin: 'Pin',
      unpin: 'Unpin',
      markRead: 'Mark as read',
      markUnread: 'Mark as unread',
      mute: 'Mute',
      unmute: 'Unmute',
      mutedTill: (s) => `Muted · ${s}`,
      mutedAlways: 'Muted',
      mute8h: '8 hours',
      mute1w: '1 week',
      muteAlways: 'Always',
      notifSound: 'Notification sound',
      kickProfile: 'Kick profile',
      clearChat: 'Clear chat',
      clearTitle: 'Clear this chat?',
      clearDesc: (n) => `All messages with ${n} are deleted from this browser.`,
      clear: 'Clear',
      block: 'Block',
      unblock: 'Unblock',
      blockTitle: (n) => `Block ${n}?`,
      blockDesc: 'Messages and requests from people you block never reach you. This applies on your other devices too.',
      blockedBar: 'You blocked this person.',
      deleteChat: 'Delete chat',
      deleteTitle: 'Delete this chat?',
      deleteDesc: (n) => `Your chat with ${n} is deleted from this browser. If they write again, it comes as a request.`,
      del: 'Delete',
      reply: 'Reply',
      copy: 'Copy',
      deleteForMe: 'Delete for me',
      replyMissing: 'Message no longer here',
      keyWrong: (n) => `Wrong message key, your message was not delivered. ${n} ${n === 1 ? 'try' : 'tries'} left. Click to enter the right one.`,
      keyLocked: (n) => `The key was wrong three times: ${n} no longer takes messages from you.`,
      msgKeyEnter: 'Message key',
      today: 'Today',
      yesterday: 'Yesterday',
      requests: 'Message requests',
      requestsDesc: "From people you don't know. No notifications or read receipts until you accept.",
      accept: 'Accept',
      decline: 'Delete',
      unproven: 'Kick account not proven',
      onlyVerified: 'Only proven people can write',
      onlyVerifiedDesc: 'Messages from people without their code in their Kick bio (or a checked safety code) go to requests.',
      bioTitle: 'Your Kick bio code',
      bioDesc: 'Add this code to your Kick bio: that is how others know the account is yours. It can be anywhere in the bio.',
      bioEdit: 'Edit on Kick',
      bioPresent: 'In your bio ✓',
      bioMissing: 'Not in your bio yet',
      emoji: 'Emoji',
      emojiSearch: 'Search emoji',
      emojiNone: 'No emoji found',
      emojiRecentEmpty: 'Emoji you use show up here',
      emojiGroups: { kickGlobal: 'Kick emotes', kickEmojis: 'Kick emoji', recent: 'Recently used', smileys: 'Smileys & emotion', people: 'People & body', nature: 'Animals & nature', food: 'Food & drink', travel: 'Travel & places', activities: 'Activities', objects: 'Objects', symbols: 'Symbols', flags: 'Flags' },
    }

let port = null
let seq = 0
const waiting = new Map()
function connect() {
  port = chrome.runtime.connect({ name: 'kciktv-messenger' })
  port.onMessage.addListener((m) => {
    if (m.type === 'reply') {
      const w = waiting.get(m.id)
      if (w) {
        waiting.delete(m.id)
        w(m.reply)
      }
    } else if (m.type === 'changed') onChanged(m.what)
  })
  port.onDisconnect.addListener(() => {
    port = null
    // The worker restarted: connect again when asked.
  })
}
function ask(type, args = {}) {
  if (!port) connect()
  const id = ++seq
  return new Promise((resolve) => {
    waiting.set(id, resolve)
    try {
      port.postMessage({ id, type, ...args })
    } catch {
      port = null
      connect()
      port.postMessage({ id, type, ...args })
    }
  })
}

const avatars = new Map()
/** kick.com's own fetch (page world, where its bot check signs requests), through main.js. */
function pageFetchJson(url) {
  return new Promise((resolve) => {
    const id = 'kcm' + Math.random().toString(36).slice(2)
    const on = (e) => {
      if (e.source !== window || !e.data || e.data.kcmReply !== id) return
      window.removeEventListener('message', on)
      resolve(e.data.body ?? null)
    }
    window.addEventListener('message', on)
    window.postMessage({ kcmFetch: id, url }, location.origin)
    setTimeout(() => {
      window.removeEventListener('message', on)
      resolve(null)
    }, 8000)
  })
}
async function kickUser(slug) {
  const url = `/api/v2/channels/${encodeURIComponent(slug.toLowerCase().replace(/_/g, '-'))}`
  let d = null
  try {
    const r = await fetch(url, { credentials: 'include' })
    if (r.ok) d = await r.json()
    else if (r.status === 404) return null
  } catch {}
  if (!d) d = await pageFetchJson(url)
  if (!d) return null
  const id = d.user_id || d.user?.id
  if (!id) return null
  const name = d.user?.username || slug
  if (d.user?.profile_pic) avatars.set(name.toLowerCase(), d.user.profile_pic)
  return { id, name, bio: d.user?.bio || '' }
}
/** The Kick account signed in on kick.com ({ id, name }), only those two. */
async function kickMe() {
  // Through the page world (main.js): kick.com wants its own bearer for this one.
  const d = await pageFetchJson('/api/v1/user')
  return d && d.id ? { id: d.id, name: d.username || '' } : null
}

/** Their Kick picture (Kick's default one when they have none), asked once a page; the worker hears it for notifications. */
const avatarAsk = new Map()
function avatar(name) {
  const key = name.toLowerCase()
  if (!avatarAsk.has(key)) {
    avatarAsk.set(
      key,
      (async () => {
        if (!avatars.has(key)) {
          try {
            await kickUser(key)
          } catch {}
        }
        const url = avatars.get(key) || defaultAvatar(key)
        ask('avatar', { name: key, url })
        return url
      })(),
    )
  }
  return avatarAsk.get(key)
}

/** Kick's default emotes, the ones everybody may use (its Global set and its emoji), from the user's own channel's list. */
let kickSets = null
let kickNames = new Map()
let kickAsking = null
function loadKickEmotes() {
  if (kickSets) return Promise.resolve(kickSets)
  if (kickAsking) return kickAsking
  kickAsking = (async () => {
    const me = myName() || 'kick'
    const url = `/emotes/${encodeURIComponent(me)}`
    let d = null
    try {
      const r = await fetch(url, { credentials: 'include', headers: { Accept: 'application/json' } })
      if (r.ok) d = await r.json()
    } catch {}
    if (!Array.isArray(d)) d = await pageFetchJson(url)
    kickAsking = null
    if (!Array.isArray(d)) return null
    const pick = (c) => (Array.isArray(c && c.emotes) ? c.emotes : [])
      .filter((e) => e && /^\d{1,18}$/.test(String(e.id)) && /^[A-Za-z0-9_]{1,64}$/.test(e.name || '') && !e.subscribers_only)
      .map((e) => ({ id: String(e.id), name: e.name }))
    const global = d.filter((c) => c && c.name === 'Global').flatMap(pick)
    const emojis = d.filter((c) => c && c.name === 'Emojis').flatMap(pick)
    kickSets = [
      { key: 'kickGlobal', emotes: global },
      { key: 'kickEmojis', emotes: emojis },
    ].filter((s) => s.emotes.length)
    kickNames = new Map(kickSets.flatMap((s) => s.emotes.map((e) => [e.name, e.id])))
    return kickSets
  })()
  return kickAsking
}
/** Kick's default emote names written as words go as Kick's tags. */
function toTags(text) {
  if (!kickNames.size) return text
  return text.replace(/(^|\s)([A-Za-z0-9_]{2,64})(?=\s|$)/g, (all, pre, name) => {
    const id = kickNames.get(name)
    return id ? `${pre}[emote:${id}:${name}]` : all
  })
}
/** A message's text with Kick's emote tags as their pictures (`big`: only a few emotes). */
function richText(text) {
  const out = []
  let last = 0
  let n = 0
  for (const m of text.matchAll(EMOTE_TAG)) {
    if (m.index > last) out.push(text.slice(last, m.index))
    out.push(el('img', { class: 'emote', src: emoteUrl(m[1]), alt: m[2], title: m[2], draggable: 'false' }))
    last = m.index + m[0].length
    n++
  }
  if (last < text.length) out.push(text.slice(last))
  const big = n > 0 && n <= 3 && !text.replace(EMOTE_TAG, '').trim()
  return { nodes: out, big }
}
const RESERVED = new Set(['', 'browse', 'categories', 'category', 'following', 'search', 'video', 'videos', 'clips', 'clip', 'dashboard', 'settings', 'subscriptions', 'messages', 'transactions', 'terms-of-service', 'privacy-policy', 'community-guidelines', 'popout'])
function pageChannel() {
  const seg = location.pathname.split('/')[1] || ''
  return RESERVED.has(seg.toLowerCase()) || !/^[A-Za-z0-9_-]{2,}$/.test(seg) ? null : seg
}

const host = document.createElement('div')
host.id = 'kciktv-messenger'
const root = host.attachShadow({ mode: 'closed' })
root.innerHTML = `<style>${CSS()}</style>
<button class="fab" title="${T.title}"><svg viewBox="0 0 24 24"><path d="M7 10V7a5 5 0 0 1 10 0v3"/><rect x="4.5" y="10" width="15" height="11" rx="3"/></svg><span class="count"></span></button>
<section class="panel" hidden><div class="view"></div></section>`
const fab = root.querySelector('.fab')
const panel = root.querySelector('.panel')
const view = root.querySelector('.view')
;(document.body || document.documentElement).appendChild(host)

let state = null
let screen = { name: 'list' }

fab.addEventListener('click', () => toggle())

// Docked in kick.com's own top bar, by the Kicks balance, as one of its buttons; the corner button
// only stays where that bar isn't (signed out, or the site changed).
const navHost = document.createElement('span')
navHost.id = 'kciktv-messenger-nav'
navHost.style.cssText = 'display:inline-flex;align-items:center;flex:none;'
const navRoot = navHost.attachShadow({ mode: 'closed' })
navRoot.innerHTML = `<style>${NAV_CSS()}</style><button class="nav" title="${T.title}" aria-label="${T.title}"><svg viewBox="0 0 24 24"><path d="M5 5.5h14a1.5 1.5 0 0 1 1.5 1.5v9a1.5 1.5 0 0 1-1.5 1.5H10l-4.5 3.5V17.5H5A1.5 1.5 0 0 1 3.5 16V7A1.5 1.5 0 0 1 5 5.5z"/><path d="M9.5 11.5v-1a2.5 2.5 0 0 1 5 0v1"/><rect x="8.5" y="11.5" width="7" height="4" rx="1"/></svg><span class="count"></span></button>`
const navBtn = navRoot.querySelector('.nav')
navBtn.addEventListener('click', (e) => {
  e.stopPropagation()
  toggle()
})
const ANCHOR = '[data-testid="kicks-top-nav"]'
function dock() {
  const anchor = document.querySelector(ANCHOR)
  if (anchor && anchor.parentElement) {
    if (!navHost.isConnected || navHost.nextElementSibling !== anchor) anchor.parentElement.insertBefore(navHost, anchor)
  } else if (navHost.isConnected) {
    navHost.remove()
  }
  const docked = navHost.isConnected
  fab.hidden = docked
  panel.classList.toggle('docked', docked)
  place()
}
/** The docked panel hangs under its button. */
function place() {
  if (!navHost.isConnected) {
    panel.style.top = panel.style.right = ''
    return
  }
  const r = navBtn.getBoundingClientRect()
  panel.style.top = `${Math.round(r.bottom + 10)}px`
  panel.style.right = `${Math.max(8, Math.round(innerWidth - r.right - 6))}px`
}
let dockQueued = false
new MutationObserver(() => {
  // The site redraws its bar now and then: back in, once a frame at most.
  if (dockQueued || (navHost.isConnected && navHost.nextElementSibling?.matches?.(ANCHOR))) return
  dockQueued = true
  requestAnimationFrame(() => {
    dockQueued = false
    dock()
  })
}).observe(document.documentElement, { childList: true, subtree: true })
addEventListener('resize', place)
dock()

// "Encrypted message" buttons by a channel's Follow button and on the chat's user card, each in its
// own shadow root so the site's styles never reach it.

const POPUP = '[data-radix-popper-content-wrapper], [role="dialog"], #user-identity'
const NAME_RE = /^[A-Za-z0-9_]{2,25}$/
const MSG_PATH = 'M5 3h10a3 3 0 0 1 3 3v6a3 3 0 0 1-3 3H9.6l-3.9 2.9A.75.75 0 0 1 4.5 17.3V15A3 3 0 0 1 2 12V6a3 3 0 0 1 3-3zm1.25 5.25a1 1 0 1 0 0 2 1 1 0 0 0 0-2zm3.75 0a1 1 0 1 0 0 2 1 1 0 0 0 0-2zm3.75 0a1 1 0 1 0 0 2 1 1 0 0 0 0-2z'
/** Uses kick.com's own data attributes so the site styles it like the bell and heart beside it. */
function secureButton(name, iconOnly, size = 'md') {
  const b = document.createElement('button')
  b.type = 'button'
  b.className = 'kciktv-secure-btn'
  Object.assign(b.dataset, { scope: 'button', part: 'root', slot: 'button', variant: 'default', size, kcmFor: name.toLowerCase() })
  if (iconOnly) b.dataset.iconOnly = 'true'
  else b.style.width = '100%'
  b.setAttribute('aria-label', T.sendSecure)
  b.title = T.sendSecure
  b.innerHTML = `<span data-scope="button" data-part="adornment" data-slot="button-adornment" aria-hidden="true"><svg width="20" height="20" viewBox="0 0 20 20" xmlns="http://www.w3.org/2000/svg" fill="none" class="inline-block shrink-0"><path fill="currentColor" fill-rule="evenodd" d="${MSG_PATH}"/></svg></span>${iconOnly ? '' : '<span data-scope="button" data-part="label" data-slot="button-label"></span>'}`
  if (!iconOnly) b.querySelector('[data-part="label"]').textContent = T.sendSecure
  b.addEventListener('click', (e) => {
    e.preventDefault()
    e.stopPropagation()
    messageUser(name)
  })
  return b
}
function myName() {
  return (state && state.linked && state.linked.kickName ? state.linked.kickName : '').toLowerCase()
}

/** The channel page: first in the bar with its Follow button (not on one's own channel). */
function profileButton() {
  const slug = pageChannel()
  for (const old of document.querySelectorAll('.kciktv-secure-btn')) {
    if (!old.closest(POPUP) && old.dataset.kcmFor !== (slug || '').toLowerCase() && !old.dataset.kcmCard) old.remove()
  }
  if (!slug || slug.toLowerCase() === myName()) return
  for (const f of document.querySelectorAll('[data-testid="follow-button"]')) {
    if (f.closest(POPUP) || f.closest('[data-kcm-card]')) continue
    // The heart sits in a `display: contents` wrapper inside the bar (bell, heart, gift, sub).
    const at = f.parentElement && f.parentElement.classList.contains('contents') ? f.parentElement : f
    const bar = at.parentElement
    if (!bar) return
    const first = bar.firstElementChild
    if (first && first.classList.contains('kciktv-secure-btn') && first.dataset.kcmFor === slug.toLowerCase()) return
    for (const b of bar.querySelectorAll(':scope > .kciktv-secure-btn')) b.remove()
    bar.prepend(secureButton(slug, true))
    return
  }
}
setInterval(profileButton, 1200)

// The chat's user card (kick.com's #user-identity, which a name in the chat opens): the button goes
// after the card's heart, in the row with "gift a sub", for the user the card shows.
function cardButton() {
  const card = document.getElementById('user-identity')
  if (!card) return
  const link = card.querySelector('a[title][href*="kick.com/"]')
  const name = link ? link.title.trim() : ''
  const have = card.querySelector('.kciktv-secure-btn')
  if (!NAME_RE.test(name) || name.toLowerCase() === myName()) {
    if (have) have.remove()
    return
  }
  if (have) {
    if (have.dataset.kcmFor === name.toLowerCase()) return
    have.remove()
  }
  const row = [...card.querySelectorAll('div.flex-wrap')].find((d) => d.querySelector(':scope > button[data-scope="button"]'))
  if (!row) return
  const btn = secureButton(name, true, 'sm')
  btn.dataset.kcmCard = '1'
  const heart = row.querySelector(':scope > button[data-icon-only="true"]')
  if (heart) heart.after(btn)
  else row.prepend(btn)
}
setInterval(cardButton, 400)

function toggle(force) {
  const show = force ?? panel.hidden
  panel.hidden = !show
  navBtn.classList.toggle('on', show)
  if (show) {
    place()
    render()
  }
  reportShown()
}

/** On screen (the panel or a chat window, in a visible tab) and which chat: presence follows it. */
let lastShown = ''
function reportShown() {
  const open = [...wins.values()].filter((w) => w.peer && !w.min)
  const on = document.visibilityState === 'visible' && (!panel.hidden || open.length > 0)
  const act = wins.get(activeKey)
  const peer = !on ? '' : act && act.peer && !act.min ? act.peer : open.length ? open[open.length - 1].peer : ''
  const key = on + ':' + peer
  if (key === lastShown) return
  lastShown = key
  ask('shown', { on, peer })
}
document.addEventListener('visibilitychange', () => {
  reportShown()
  // Back to the tab: what came meanwhile in the open windows is read now.
  if (document.visibilityState !== 'visible') return
  for (const w of wins.values()) if (w.peer && !w.min) ask('read', { peer: w.peer })
})

chrome.runtime.onMessage.addListener((m) => {
  if (m.type === 'toggle') toggle()
  if (m.type === 'openChat') openChat(m.peer)
  // A message request's notification: the list (requests on top).
  if (m.type === 'openList') {
    screen = { name: 'list' }
    toggle(true)
  }
})

async function refreshState() {
  state = await ask('state')
  // Waiting requests count too: else nobody would notice them.
  const reqs = (state.requests || []).length
  const n = (state.unread || 0) + reqs
  const count = n ? String(Math.min(n, 99)) : ''
  fab.querySelector('.count').textContent = count
  fab.classList.toggle('has', n > 0)
  navBtn.querySelector('.count').textContent = count
  navBtn.classList.toggle('has', n > 0)
  navBtn.title = reqs ? T.requestsWaiting(reqs) : T.title || ''
}

/** Someone wrote without proof: their Kick bio may carry their code (once in ten minutes each). */
const bioReadAt = new Map()
async function checkBioOf(contact) {
  if (!contact || contact.kickVerified) return
  const t = Date.now()
  if (t - (bioReadAt.get(contact.identity) || 0) < 600_000) return
  bioReadAt.set(contact.identity, t)
  const u = await kickUser(contact.kickName).catch(() => null)
  if (u && u.id === contact.kickId) await ask('bio', { peer: contact.identity, bio: u.bio })
}
function bioHasCode(bio, code) {
  const flat = (bio || '').toLowerCase().replace(/[^a-z0-9]/g, '')
  return !!code && flat.includes(code.toLowerCase())
}

async function onChanged(what) {
  if (what && what.type === 'request' && document.visibilityState === 'visible') {
    ask('contact', { peer: what.peer }).then((r) => checkBioOf(r && r.contact))
  }
  const w = what && what.peer ? wins.get(what.peer) : null
  if (what && what.type === 'message' && w) {
    if (!w.messages.some((m) => m.id === what.message.id)) w.messages.push(what.message)
    if (!what.message.mine) {
      if (w.min) w.unread++
      else if (document.visibilityState === 'visible') ask('read', { peer: w.peer })
    }
    const l = w.list
    const atEnd = !l || l.scrollHeight - l.scrollTop - l.clientHeight < 60
    renderWin(w, what.message.mine || atEnd)
  }
  if (what && what.type === 'presence') {
    if (w) {
      w.presence = { online: what.online, lastSeen: what.lastSeen }
      if (!w.min && w.mode === 'chat') renderWin(w, false)
    }
    return
  }
  if (what && what.type === 'status' && w) {
    const m = w.messages.find((x) => x.id === what.id)
    if (m) m.status = what.status
    if (!w.min && w.mode === 'chat') renderWin(w, false)
    return
  }
  await refreshState()
  if (what === 'contacts') for (const x of wins.values()) syncWin(x)
  if (what === 'relays') {
    const sub = view.querySelector('header .sub')
    if (sub && (screen.name === 'list' || !state.linked)) sub.textContent = relayText()
    return
  }
  if (what === 'linked') {
    if (!state.linked || state.removed) for (const x of [...wins.values()]) closeWin(x)
    if (screen.name !== 'list') screen = { name: 'list' }
  }
  if (!panel.hidden && (screen.name === 'list' || what === 'linked')) render()
}

async function render() {
  await refreshState()
  if (screen.name === 'keyImport') return renderKeyImport()
  if (screen.name === 'keyExport' && state.holder) return renderKeyExport()
  if (!state.linked || state.removed) return renderLink()
  if (screen.name === 'settings') return renderSettings()
  renderList()
}

function el(tag, attrs = {}, ...kids) {
  const e = document.createElement(tag)
  for (const [k, v] of Object.entries(attrs)) {
    if (k === 'class') e.className = v
    else if (k.startsWith('on')) e.addEventListener(k.slice(2), v)
    else if (v != null && v !== false) e.setAttribute(k, v === true ? '' : v)
  }
  for (const k of kids.flat()) if (k != null) e.append(k.nodeType ? k : document.createTextNode(String(k)))
  return e
}

function header(title, sub, { back, actions = [] } = {}) {
  return el(
    'header',
    {},
    back ? el('button', { class: 'icon', title: T.back, onclick: back }, svg('back')) : null,
    el('div', { class: 'titles' }, el('div', { class: 'title' }, title), sub ? el('div', { class: 'sub' }, sub) : null),
    ...actions,
    el('button', { class: 'icon', title: T.close, onclick: () => toggle(false) }, svg('close')),
  )
}

function relayText() {
  const r = state.relays
  return r.total && r.up ? T.relays(r.up, r.total) : T.connecting
}

async function renderLink() {
  if (state.removed) {
    view.replaceChildren(
      header(T.title, null),
      el('div', { class: 'pad' }, el('p', {}, T.removed), el('button', { class: 'primary', onclick: async () => { await ask('unlink'); render() } }, T.relink)),
    )
    return
  }
  const err = el('div', { class: 'err', hidden: true })
  const nameInput = el('input', { placeholder: T.kickName, spellcheck: 'false', autocomplete: 'off' })
  for (const k of ['keydown', 'keyup', 'keypress']) nameInput.addEventListener(k, (e) => e.stopPropagation())
  const nameBox = el('div', { class: 'field', hidden: true }, nameInput)
  const create = async () => {
    err.hidden = false
    err.className = 'err muted'
    err.textContent = T.working
    let kick = await kickMe().catch(() => null)
    if (!kick) {
      // Not readable: the name, typed (its public id from the channel page).
      const typed = (nameBox.querySelector('input').value || '').trim().replace(/^@/, '')
      if (!typed) {
        nameBox.hidden = false
        err.className = 'err muted'
        err.textContent = T.kickNameAsk
        nameBox.querySelector('input').focus()
        return
      }
      const u = await kickUser(typed).catch(() => null)
      if (!u) {
        err.className = 'err'
        err.textContent = T.noUser
        return
      }
      kick = { id: u.id, name: u.name }
    }
    const r = await ask('createKey', { kick })
    if (r.error) {
      err.className = 'err'
      err.textContent = keyError(r.error)
      return
    }
    screen = { name: 'list' }
    render()
  }
  const { offer } = await ask('linkOffer')
  const qr = qrcode(0, 'M')
  qr.addData(offer)
  qr.make()
  const box = el('div', { class: 'qr' })
  box.innerHTML = qr.createSvgTag({ cellSize: 4, margin: 2, scalable: true })
  view.replaceChildren(
    header(T.linkTitle, relayText()),
    el(
      'div',
      { class: 'pad' },
      el('p', {}, T.linkBody),
      box,
      el('p', { class: 'muted' }, T.linkSteps),
      el('div', { class: 'row-between' }, el('span', { class: 'muted small' }, `${T.thisDevice}: ${state.deviceName}`), el('span', { class: 'wait' }, T.linkWaiting)),
      el('p', { class: 'muted small or' }, T.orNew),
      err,
      nameBox,
      el('button', { class: 'secondary', onclick: create }, T.createKey),
      el('button', { class: 'secondary', onclick: () => { screen = { name: 'keyImport' }; render() } }, T.importKey),
    ),
  )
}

function keyError(e) {
  const m = String(e || '')
  if (m.includes('wrong password')) return T.wrongPassword
  if (m.includes('not a key')) return T.notAKey
  if (m.includes('other account')) return T.otherAccount
  if (m.includes('kick login')) return T.kickLogin
  if (m.includes('too many')) return T.tooMany
  return T.failed
}

async function renderKeyImport() {
  const text = el('textarea', { rows: 3, placeholder: T.keyText, spellcheck: 'false', class: 'mono' })
  const pw = el('input', { type: 'password', placeholder: T.password, autocomplete: 'off' })
  for (const x of [text, pw]) for (const k of ['keydown', 'keyup', 'keypress']) x.addEventListener(k, (e) => e.stopPropagation())
  const err = el('div', { class: 'err', hidden: true })
  const go = el('button', { class: 'primary' }, T.importKey)
  go.addEventListener('click', async () => {
    if (!text.value.trim() || !pw.value) return
    go.disabled = true
    err.hidden = false
    err.className = 'err muted'
    err.textContent = T.working
    const kick = await kickMe().catch(() => null)
    const r = await ask('importKey', { text: text.value.trim(), password: pw.value, kick })
    go.disabled = false
    if (r.error) {
      err.className = 'err'
      err.textContent = keyError(r.error)
      return
    }
    pw.value = ''
    screen = { name: 'list' }
    render()
  })
  view.replaceChildren(
    header(T.importKey, null, { back: () => { screen = { name: state.linked && !state.removed ? 'settings' : 'list' }; render() } }),
    el('div', { class: 'pad' }, el('p', {}, T.importDesc), el('div', { class: 'box' }, text), el('div', { class: 'field' }, pw), err, go),
  )
}

function renderKeyExport() {
  const p1 = el('input', { type: 'password', placeholder: T.password, autocomplete: 'new-password' })
  const p2 = el('input', { type: 'password', placeholder: T.passwordAgain, autocomplete: 'new-password' })
  for (const x of [p1, p2]) for (const k of ['keydown', 'keyup', 'keypress']) x.addEventListener(k, (e) => e.stopPropagation())
  const err = el('div', { class: 'err', hidden: true })
  const out = el('div', {})
  const go = el('button', { class: 'primary' }, T.exportKey)
  go.addEventListener('click', async () => {
    err.hidden = false
    err.className = 'err'
    if (p1.value.length < 10) return (err.textContent = T.passwordShort)
    if (p1.value !== p2.value) return (err.textContent = T.passwordMismatch)
    err.className = 'err muted'
    err.textContent = T.working
    go.disabled = true
    const r = await ask('exportKey', { password: p1.value })
    go.disabled = false
    p1.value = p2.value = ''
    if (r.error || !r.text) {
      err.className = 'err'
      err.textContent = T.failed
      return
    }
    err.hidden = true
    const qr = qrcode(0, 'M')
    qr.addData(r.text)
    qr.make()
    const box = el('div', { class: 'qr' })
    box.innerHTML = qr.createSvgTag({ cellSize: 4, margin: 2, scalable: true })
    const copy = el('button', { class: 'secondary' }, T.copy)
    copy.addEventListener('click', async () => {
      await navigator.clipboard.writeText(r.text).catch(() => {})
      copy.textContent = T.copied
    })
    out.replaceChildren(el('p', { class: 'muted' }, T.exportReady), box, el('div', { class: 'keytext mono' }, r.text), copy)
    go.hidden = true
    p1.parentElement.hidden = p2.parentElement.hidden = true
  })
  view.replaceChildren(
    header(T.exportKey, null, { back: () => { screen = { name: 'settings' }; render() } }),
    el('div', { class: 'pad' }, el('p', {}, T.exportDesc), el('div', { class: 'field' }, p1), el('div', { class: 'field' }, p2), err, go, out),
  )
}

let draft = { text: '', focused: false }
let autoStart = null

function renderList() {
  const input = el('input', { placeholder: T.newChat, spellcheck: 'false', autocomplete: 'off' })
  input.value = draft.text
  input.addEventListener('input', () => (draft.text = input.value))
  input.addEventListener('focus', () => (draft.focused = true))
  input.addEventListener('blur', () => (draft.focused = false))
  const err = el('div', { class: 'err', hidden: true })
  const go = el('button', { class: 'send', title: T.newChat }, svg('arrow'))
  const start = async (name) => {
    name = (name || '').trim().replace(/^@/, '')
    if (!name) return
    err.hidden = false
    err.className = 'err muted'
    err.textContent = T.searching
    let user = null
    try {
      user = await kickUser(name)
    } catch {}
    if (!user) {
      err.className = 'err'
      err.textContent = T.noUser
      return
    }
    const { contact } = await ask('find', { kickId: user.id, bio: user.bio })
    if (!contact) {
      err.className = 'err'
      err.textContent = T.notFound(user.name)
      return
    }
    err.hidden = true
    draft = { text: '', focused: false }
    openChat(contact.identity)
  }
  go.addEventListener('click', () => start(input.value))
  input.addEventListener('keydown', (e) => {
    e.stopPropagation()
    if (e.key === 'Enter') start(input.value)
  })
  input.addEventListener('keyup', (e) => e.stopPropagation())
  input.addEventListener('keypress', (e) => e.stopPropagation())

  const here = pageChannel()
  const chip = here ? el('button', { class: 'chip', onclick: () => start(here) }, svg('lock'), T.writeTo('@' + here)) : null

  const list = el('div', { class: 'list' })
  const requests = state.requests || []
  if (requests.length) {
    list.append(el('div', { class: 'label' }, `${T.requests}  ${requests.length}`), el('div', { class: 'rdesc' }, T.requestsDesc))
    for (const r of requests.slice(0, 10)) {
      list.append(requestRow(r))
      checkBioOf(r.contact)
    }
  }
  if (!state.conversations.length) list.append(el('div', { class: 'empty' }, T.empty))
  for (const c of state.conversations) list.append(row(c))

  view.replaceChildren(
    header(T.title, relayText(), {
      actions: [el('button', { class: 'icon', title: T.settings, onclick: () => { screen = { name: 'settings' }; render() } }, svg('gear'))],
    }),
    el('div', { class: 'newchat' }, el('div', { class: 'field' }, input, go), err, chip),
    list,
  )
  // Asked from a profile or a chat user card before linking: looked up straight away.
  if (autoStart) {
    const n = autoStart
    autoStart = null
    input.value = draft.text = n
    start(n)
  }
  if (draft.focused) {
    input.focus()
    input.setSelectionRange(input.value.length, input.value.length)
  }
}

/** The bio code, the switches, the key and the account: away from the conversations. */
function renderSettings() {
  // Presence, read receipts (off works both ways for each) and who may write.
  const opts = el('div', { class: 'opts' })
  ask('settings').then((st) => {
    const opt = (key, title, desc) => {
      const box = el('input', { type: 'checkbox' })
      box.checked = !!st[key]
      box.addEventListener('change', () => ask('settings', { set: { [key]: box.checked } }))
      return el('label', { class: 'opt' }, el('span', { class: 'texts' }, el('span', { class: 'otitle' }, title), el('span', { class: 'odesc' }, desc)), box)
    }
    // Who may write: strangers as requests, or nobody new (no one writes straight in).
    const radio = (value, title, desc) => {
      const box = el('input', { type: 'radio', name: 'kcm-policy' })
      box.checked = st.policy === value
      box.addEventListener('change', async () => {
        if (box.checked) await ask('settings', { set: { policy: value } })
        refreshState()
      })
      return el('label', { class: 'opt' }, el('span', { class: 'texts' }, el('span', { class: 'otitle' }, title), el('span', { class: 'odesc' }, desc)), box)
    }
    // The message key: on (a new random one), off, shown big, copied with a click.
    const keyBox = el('input', { type: 'checkbox' })
    keyBox.checked = !!st.key
    keyBox.addEventListener('change', async () => {
      const key = keyBox.checked ? (await ask('newKey')).key : null
      await ask('settings', { set: { key } })
      renderSettings()
    })
    const keyRow = st.key
      ? el(
          'div',
          { class: 'keyrow' },
          el('button', {
            class: 'keyval',
            title: T.keyCopied,
            onclick: (e) => {
              navigator.clipboard.writeText(st.key).catch(() => {})
              const b = e.currentTarget
              b.dataset.copied = '1'
              setTimeout(() => delete b.dataset.copied, 1200)
            },
          }, st.key.split('').join(' ')),
          el('button', {
            class: 'keynew',
            onclick: async () => {
              const { key } = await ask('newKey')
              await ask('settings', { set: { key } })
              renderSettings()
            },
          }, T.newKey),
        )
      : null
    opts.replaceChildren(
      opt('presence', T.showPresence, T.showPresenceDesc),
      opt('readReceipts', T.readReceipts, T.readReceiptsDesc),
      el('div', { class: 'olabel' }, T.whoCanWrite),
      radio('contacts', T.policyContacts, T.policyContactsDesc),
      radio('nobody', T.policyNobody, T.policyNobodyDesc),
      el('label', { class: 'opt' }, el('span', { class: 'texts' }, el('span', { class: 'otitle' }, T.msgKey), el('span', { class: 'odesc' }, T.msgKeyDesc)), keyBox),
      keyRow || '',
    )
  })
  const item = (title, onclick, danger) => el('button', { class: 'sitem' + (danger ? ' danger' : ''), onclick }, el('span', {}, title), svg('chev'))
  view.replaceChildren(
    header(T.settings, T.linkedAs(state.linked.kickName), { back: () => { screen = { name: 'list' }; render() } }),
    el(
      'div',
      { class: 'list settings' },
      bioCard(),
      el('div', { class: 'label' }, T.privacy),
      opts,
      el('div', { class: 'label' }, T.account),
      el(
        'div',
        { class: 'group' },
        state.holder ? item(T.exportKey, () => { screen = { name: 'keyExport' }; render() }) : null,
        item(T.importKey, () => { screen = { name: 'keyImport' }; render() }),
        item(T.unlink, async () => {
          if (confirm(state.holder ? T.unlinkConfirm + '\n\n' + T.holderNote : T.unlinkConfirm)) {
            await ask('unlink')
            render()
          }
        }, true),
      ),
    ),
  )
}

/** Someone not proven yet: what they wrote (plain text), accept or delete. */
function requestRow(r) {
  const c = r.contact
  const img = el('div', { class: 'avatar small' }, (c.kickName || '?')[0].toUpperCase())
  avatar(c.kickName).then((u) => {
    if (u) img.replaceChildren(el('img', { src: u, alt: '' }))
  })
  const last = r.messages[r.messages.length - 1]
  return el(
    'div',
    { class: 'req' },
    el(
      'div',
      { class: 'line' },
      img,
      el('div', { class: 'meta' }, el('div', { class: 'name' }, c.kickName), el('div', { class: 'unproven' + (c.kickVerified ? ' proven' : '') }, c.kickVerified ? T.kickVerified : T.unproven)),
      last ? el('span', { class: 'time' }, when(last.at)) : null,
    ),
    el('div', { class: 'rtext' }, r.messages.slice(-3).map((m) => plainText(m.text)).join('\n')),
    el(
      'div',
      { class: 'rbtns' },
      el('button', { class: 'secondary', onclick: async () => { await ask('deleteRequest', { peer: c.identity }); render() } }, T.decline),
      el('button', { class: 'primary', onclick: async () => { await ask('acceptRequest', { peer: c.identity }); openChat(c.identity) } }, T.accept),
    ),
  )
}

/** The user's own code for their Kick bio: copy it, edit the bio on Kick, see whether it is there. */
function bioCard() {
  const code = el('div', { class: 'biocode', title: T.copy })
  const status = el('span', { class: 'biostate' })
  const copyBtn = el('button', { class: 'secondary' }, T.copy)
  const card = el(
    'div',
    { class: 'bio', hidden: true },
    el('div', { class: 'row-between' }, el('span', { class: 'otitle' }, T.bioTitle), status),
    el('div', { class: 'odesc' }, T.bioDesc),
    code,
    el('div', { class: 'rbtns' }, copyBtn, el('button', { class: 'secondary', onclick: () => { copy(); window.open('https://kick.com/settings/profile', '_blank', 'noopener') } }, T.bioEdit)),
  )
  let text = ''
  const copy = () => {
    if (!text) return
    navigator.clipboard.writeText(text).catch(() => {})
    copyBtn.textContent = T.copied
    setTimeout(() => (copyBtn.textContent = T.copy), 1500)
  }
  code.addEventListener('click', copy)
  copyBtn.addEventListener('click', copy)
  ask('myCode').then(async (r) => {
    if (!r || !r.code) return
    text = r.code
    code.textContent = r.code
    card.hidden = false
    const u = state.linked && state.linked.kickName ? await kickUser(state.linked.kickName).catch(() => null) : null
    if (!u) return
    const ok = bioHasCode(u.bio, r.code)
    status.textContent = ok ? T.bioPresent : T.bioMissing
    status.classList.toggle('ok', ok)
  })
  return card
}

function row(c) {
  const img = el('div', { class: 'avatar' }, (c.kickName || '?')[0].toUpperCase())
  avatar(c.kickName).then((u) => {
    if (u) img.replaceChildren(el('img', { src: u, alt: '' }))
  })
  const last = c.last
  const preview = last ? (last.mine ? T.you : '') + plainText(last.text) : T.e2e
  const p = c.prefs || {}
  const unread = c.unread || p.markedUnread
  const more = el('button', { class: 'icon sm cmore', title: T.options, onclick: (e) => { e.stopPropagation(); const r = more.getBoundingClientRect(); chatMenu(r.right - 4, r.bottom + 2, c, null, true) } }, svg('more'))
  return el(
    'div',
    {
      class: 'conv' + (unread ? ' unread' : '') + (c.muted ? ' muted-c' : ''),
      role: 'button',
      tabindex: '0',
      onclick: () => openChat(c.identity),
      onkeydown: (e) => {
        if (e.key === 'Enter') openChat(c.identity)
      },
      oncontextmenu: (e) => {
        e.preventDefault()
        chatMenu(e.clientX, e.clientY, c, null)
      },
    },
    img,
    el(
      'div',
      { class: 'meta' },
      el('div', { class: 'line' }, el('span', { class: 'name' }, c.kickName), c.keyChanged ? svg('lock', 'warn') : c.verified || c.kickVerified ? svg('lock', 'ok') : null, last ? el('span', { class: 'time' }, when(last.at)) : null),
      el(
        'div',
        { class: 'line' },
        el('span', { class: 'preview' }, c.blocked ? T.blockedBar : preview),
        c.muted ? svg('belloff', 'flag') : null,
        p.pinnedAt ? svg('pin', 'flag') : null,
        c.unread ? el('span', { class: 'badge' + (c.muted ? ' grey' : '') }, c.unread > 99 ? '99+' : c.unread) : p.markedUnread ? el('span', { class: 'badge dot' }) : null,
        more,
      ),
    ),
  )
}

let menuEl = null
function closeMenu() {
  if (menuEl) menuEl.remove()
  menuEl = null
}
// Anywhere else (the page, or another part of the panels): the menu goes.
addEventListener('pointerdown', (e) => e.target !== host && closeMenu(), true)
root.addEventListener('pointerdown', (e) => menuEl && !e.composedPath().includes(menuEl) && closeMenu(), true)
addEventListener('keydown', (e) => e.key === 'Escape' && closeMenu(), true)
addEventListener('resize', closeMenu)
addEventListener('wheel', (e) => e.target !== host && closeMenu(), { capture: true, passive: true })

/** A small glass menu at (x, y) (right-aligned there when `alignRight`): items are
 *  { icon, label, danger, on, run }, { icon, label, chips: [{ label, run }] }, 'sep' or null. */
function popMenu(x, y, items, alignRight) {
  closeMenu()
  const box = el('div', { class: 'pmenu', role: 'menu' })
  const done = (run) => () => {
    closeMenu()
    run()
  }
  let sep = false
  for (const it of items) {
    if (!it) continue
    if (it === 'sep') {
      sep = box.childElementCount > 0
      continue
    }
    if (sep) box.append(el('div', { class: 'psep' }))
    sep = false
    if (it.chips) {
      box.append(
        el(
          'div',
          { class: 'pgroup' },
          el('div', { class: 'plabel' }, svg(it.icon), el('span', {}, it.label)),
          el('div', { class: 'pchips' }, ...it.chips.map((ch) => el('button', { class: 'pchip', onclick: done(ch.run) }, ch.label))),
        ),
      )
      continue
    }
    box.append(
      el(
        'button',
        { class: 'pitem' + (it.danger ? ' danger' : ''), role: 'menuitem', onclick: done(it.run) },
        svg(it.icon),
        el('span', {}, it.label),
        it.on != null ? el('span', { class: 'ptoggle' + (it.on ? ' on' : '') }) : '',
      ),
    )
  }
  for (const t of ['keydown', 'keyup', 'keypress']) box.addEventListener(t, (e) => e.stopPropagation())
  root.append(box)
  const r = box.getBoundingClientRect()
  const left = alignRight ? x - r.width : x
  box.style.left = Math.round(Math.max(8, Math.min(left, innerWidth - r.width - 8))) + 'px'
  box.style.top = Math.round(Math.max(8, Math.min(y, innerHeight - r.height - 8))) + 'px'
  menuEl = box
}

/** A glass "are you sure" with one red button. */
function confirmBox(title, msg, ok, run) {
  closeMenu()
  const shade = el('div', { class: 'shade' })
  const close = () => shade.remove()
  shade.addEventListener('pointerdown', (e) => e.target === shade && close())
  shade.addEventListener('keydown', (e) => {
    e.stopPropagation()
    if (e.key === 'Escape') close()
  })
  const okBtn = el('button', { class: 'redbtn', onclick: () => { close(); run() } }, ok)
  shade.append(
    el(
      'div',
      { class: 'cbox', role: 'dialog' },
      el('div', { class: 'ctitle' }, title),
      el('p', {}, msg),
      el('div', { class: 'cbtns' }, el('button', { class: 'secondary', onclick: close }, T.cancel), okBtn),
    ),
  )
  root.append(shade)
  okBtn.focus()
}

/** Pin, read, mute, sound, key, profile, clear, block, delete: from the list (w null) or a window. */
function chatMenu(x, y, c, w, alignRight) {
  const peer = c.identity
  const name = c.kickName
  const p = c.prefs || {}
  const set = (patch) => ask('chatPrefs', { peer, patch })
  const hour = 3600_000
  const items = [
    { icon: 'pin', label: p.pinnedAt ? T.unpin : T.pin, run: () => set({ pinned: !p.pinnedAt }) },
    w ? null : c.unread || p.markedUnread ? { icon: 'check', label: T.markRead, run: () => ask('read', { peer }) } : { icon: 'dot', label: T.markUnread, run: () => set({ markedUnread: true }) },
    'sep',
    c.muted
      ? { icon: 'bell', label: T.unmute, run: () => set({ mutedUntil: 0 }) }
      : {
          icon: 'belloff',
          label: T.mute,
          chips: [
            { label: T.mute8h, run: () => set({ mutedUntil: Date.now() + 8 * hour }) },
            { label: T.mute1w, run: () => set({ mutedUntil: Date.now() + 168 * hour }) },
            { label: T.muteAlways, run: () => set({ mutedUntil: -1 }) },
          ],
        },
    { icon: 'sound', label: T.notifSound, on: !p.noSound, run: () => set({ noSound: !p.noSound }) },
    'sep',
    c.keyRequired ? { icon: 'key', label: T.msgKeyEnter, run: () => keyMode(peer) } : null,
    { icon: 'user', label: T.kickProfile, run: () => window.open('https://kick.com/' + encodeURIComponent(name), '_blank', 'noopener') },
    'sep',
    { icon: 'msgx', label: T.clearChat, run: () => confirmBox(T.clearTitle, T.clearDesc(name), T.clear, () => ask('clear', { peer })) },
    c.blocked
      ? { icon: 'block', label: T.unblock, run: () => ask('block', { peer, on: false }) }
      : { icon: 'block', label: T.block, danger: true, run: () => confirmBox(T.blockTitle(name), T.blockDesc, T.block, () => ask('block', { peer, on: true })) },
    {
      icon: 'trash',
      label: T.deleteChat,
      danger: true,
      run: () =>
        confirmBox(T.deleteTitle, T.deleteDesc(name), T.del, async () => {
          const open = wins.get(peer)
          if (open) closeWin(open)
          await ask('delete', { peer })
        }),
    },
  ]
  popMenu(x, y, items, alignRight)
}

/** Their message key, in their window. */
async function keyMode(peer) {
  await openChat(peer)
  const w = wins.get(peer)
  if (!w) return
  w.mode = 'key'
  renderWin(w, true)
}

/** A message: reply, copy, delete here. */
function messageMenu(x, y, w, m) {
  popMenu(x, y, [
    w.contact && !w.contact.blocked ? { icon: 'reply', label: T.reply, run: () => setReply(w, m) } : null,
    { icon: 'copy', label: T.copy, run: () => navigator.clipboard.writeText(plainText(m.text)).catch(() => {}) },
    'sep',
    { icon: 'trash', label: T.deleteForMe, danger: true, run: () => ask('deleteMessage', { peer: w.peer, id: m.id }) },
  ])
}

function setReply(w, m) {
  w.reply = m ? { id: m.id, text: m.text, mine: m.mine } : null
  renderWin(w, false)
  w.ta.focus()
}

/** A window's contact (and messages) again, after its settings or messages changed elsewhere. */
async function syncWin(w) {
  if (!w.peer || w.mode === 'note') return
  const r = await ask(w.min ? 'contact' : 'messages', { peer: w.peer })
  if (!r.contact || wins.get(w.key) !== w) return
  w.contact = r.contact
  if (r.messages) {
    w.messages = r.messages.slice()
    if (w.reply && !w.messages.some((m) => m.id === w.reply.id)) w.reply = null
  }
  if (w.mode === 'chat' || w.min) renderWin(w, false)
}

// One small window per conversation on the bottom edge, left of kick.com's chat. The header slides it;
// a double-click puts it back in the row. Open windows survive a tab reload.
const wins = new Map() // peer identity (or 'name:x' while looking them up) → window
let activeKey = null
let zTop = 0
const WIN_W = 328
const MIN_W = 240
const Z_WIN = 2147483100

/** Where the row ends on the right: left of kick.com's chat when it is there. */
function edgeRight() {
  const ch = document.getElementById('channel-chatroom')
  const r = ch ? ch.getBoundingClientRect() : null
  return r && r.width > 0 && r.height > 0 && r.left > innerWidth / 2 && r.right >= innerWidth - 4 ? Math.round(innerWidth - r.left + 12) : 16
}
const winWidth = (w) => (w.min ? MIN_W : WIN_W)
const clampX = (w, x) => Math.round(Math.min(Math.max(0, x), innerWidth - winWidth(w)))
/** The row from the right, newest nearest the edge; slid ones stay where they were put. */
function layoutWins() {
  let at = innerWidth - edgeRight()
  for (const w of [...wins.values()].reverse()) {
    if (w.x != null) continue
    at -= winWidth(w)
    w.el.style.left = Math.max(0, at) + 'px'
    at -= 10
  }
  for (const w of wins.values()) if (w.x != null) w.el.style.left = clampX(w, w.x) + 'px'
}
setInterval(() => wins.size && layoutWins(), 1500)
addEventListener('resize', () => wins.size && layoutWins())

function makeWin(key, name) {
  const w = { key, peer: null, name, contact: null, messages: [], presence: null, min: false, x: null, mode: 'chat', unread: 0, note: null, used: Date.now() }
  w.el = el('section', { class: 'win' })
  w.el.addEventListener('pointerdown', () => focusWin(w), true)
  // Typing here never reaches kick.com's own shortcuts.
  for (const t of ['keydown', 'keyup', 'keypress']) w.el.addEventListener(t, (e) => e.stopPropagation())
  w.ta = el('textarea', { rows: 1, placeholder: T.input, maxlength: 4000 })
  w.ta.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && w.emojiOpen) return toggleEmoji(w, false)
    if (e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault()
      sendFrom(w)
    }
  })
  w.ta.addEventListener('input', () => {
    w.ta.style.height = 'auto'
    w.ta.style.height = Math.min(w.ta.scrollHeight, 110) + 'px'
  })
  const cap = Math.max(1, Math.floor((innerWidth - edgeRight() - 16) / (WIN_W + 10)))
  const open = [...wins.values()].sort((a, b) => a.used - b.used)
  while (open.length >= cap) closeWin(open.shift())
  wins.set(key, w)
  w.el.style.zIndex = String(Z_WIN + ++zTop)
  root.append(w.el)
  layoutWins()
  return w
}

function focusWin(w) {
  w.used = Date.now()
  activeKey = w.key
  if (zTop > 400) {
    // Renumbered now and then, in the same order.
    zTop = 0
    for (const x of [...wins.values()].sort((a, b) => Number(a.el.style.zIndex) - Number(b.el.style.zIndex))) x.el.style.zIndex = String(Z_WIN + ++zTop)
  }
  if (Number(w.el.style.zIndex) !== Z_WIN + zTop) w.el.style.zIndex = String(Z_WIN + ++zTop)
  reportShown()
}

function closeWin(w) {
  if (w.peer && !w.min) ask('close', { peer: w.peer })
  w.el.remove()
  wins.delete(w.key)
  if (activeKey === w.key) activeKey = null
  layoutWins()
  saveWins()
  reportShown()
}

async function setMin(w, min) {
  if (w.min === min) return
  w.min = min
  if (!w.peer) return renderWin(w)
  if (min) {
    ask('close', { peer: w.peer })
    w.mode = 'chat'
    renderWin(w)
  } else {
    await openIn(w)
    focusWin(w)
    w.ta.focus()
  }
  saveWins()
  reportShown()
}

/** Its messages (and read now). */
async function openIn(w) {
  const r = await ask('open', { peer: w.peer })
  if (!r.contact) return closeWin(w)
  w.contact = r.contact
  w.messages = r.messages.slice()
  w.unread = 0
  w.presence = await ask('presence', { peer: w.peer })
  if (wins.get(w.key) === w) renderWin(w, true)
}

async function openChat(peer, opts = {}) {
  if (!peer) return
  const have = wins.get(peer)
  if (have) {
    if (have.min && !opts.min) await setMin(have, false)
    else if (!opts.min) have.ta.focus()
    focusWin(have)
    return
  }
  if (!state) await refreshState()
  const conv = (state.conversations || []).find((x) => x.identity === peer)
  const req = (state.requests || []).find((r) => r.contact.identity === peer)
  const w = makeWin(peer, conv ? conv.kickName : req ? req.contact.kickName : '')
  if (!opts.min && !panel.hidden) toggle(false)
  await attach(w, peer, opts)
}

async function attach(w, peer, opts = {}) {
  w.peer = peer
  w.mode = 'chat'
  w.note = null
  if (Number.isFinite(opts.x)) w.x = opts.x
  if (opts.min) {
    w.min = true
    const r = await ask('contact', { peer })
    if (!r.contact) return closeWin(w)
    w.contact = r.contact
    const conv = (state.conversations || []).find((x) => x.identity === peer)
    w.unread = conv ? conv.unread || 0 : 0
    renderWin(w)
  } else {
    await openIn(w)
    if (wins.get(w.key) !== w) return
    focusWin(w)
    w.ta.focus()
  }
  saveWins()
  reportShown()
  // Not proven yet: their Kick bio may carry their code (kick.com's word).
  const c = w.contact
  if (c && !c.kickVerified) {
    const u = await kickUser(c.kickName).catch(() => null)
    if (u && u.id === c.kickId && wins.get(w.key) === w) {
      const b = await ask('bio', { peer, bio: u.bio })
      if (b.ok && b.contact && wins.get(w.key) === w) {
        w.contact = b.contact
        renderWin(w, false)
      }
    }
  }
}

/** "Encrypted message" on a profile or a chat user card: straight to their window. */
async function messageUser(name) {
  if (!/^[A-Za-z0-9_-]{2,30}$/.test(name || '')) return
  await refreshState()
  if (!state.linked || state.removed) {
    // Not set up here yet: the panel (it looks them up once linked).
    autoStart = name
    screen = { name: 'list' }
    toggle(true)
    return
  }
  const lower = name.toLowerCase()
  for (const w of wins.values()) {
    if ((w.contact ? w.contact.kickName : w.name || '').toLowerCase() === lower) {
      if (w.min) await setMin(w, false)
      focusWin(w)
      return
    }
  }
  const conv = (state.conversations || []).find((c) => (c.kickName || '').toLowerCase() === lower)
  if (conv) return openChat(conv.identity)
  if (!panel.hidden) toggle(false)
  const w = makeWin('name:' + lower, name)
  w.mode = 'note'
  w.note = { text: T.searching, bad: false }
  renderWin(w)
  focusWin(w)
  let user = null
  try {
    user = await kickUser(name)
  } catch {}
  if (wins.get(w.key) !== w) return
  if (!user) {
    w.note = { text: T.noUser, bad: true }
    return renderWin(w)
  }
  w.name = user.name
  const { contact } = await ask('find', { kickId: user.id, bio: user.bio })
  if (wins.get(w.key) !== w) return
  if (!contact) {
    w.note = { text: T.notFound(user.name), bad: true }
    return renderWin(w)
  }
  wins.delete(w.key)
  if (wins.has(contact.identity)) {
    w.el.remove()
    return openChat(contact.identity)
  }
  w.key = contact.identity
  wins.set(w.key, w)
  activeKey = w.key
  await attach(w, contact.identity)
}

function sendFrom(w) {
  const text = toTags(w.ta.value.trim())
  if (!text || !w.peer) return
  w.ta.value = ''
  w.ta.style.height = 'auto'
  const replyTo = w.reply ? w.reply.id : null
  if (w.reply) {
    w.reply = null
    renderWin(w, true)
  }
  ask('send', { peer: w.peer, text, replyTo })
}

/** The header slides the window along the bottom edge (and, minimized, opens it on a click). */
function grab(w, head) {
  head.addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || e.target.closest('button')) return
    e.preventDefault()
    const left = w.el.getBoundingClientRect().left
    const sx = e.clientX
    let moved = false
    const move = (ev) => {
      const dx = ev.clientX - sx
      if (!moved && Math.abs(dx) < 5) return
      if (!moved) {
        moved = true
        w.el.classList.add('sliding')
      }
      w.x = clampX(w, left + dx)
      w.el.style.left = w.x + 'px'
    }
    const up = () => {
      removeEventListener('pointermove', move, true)
      removeEventListener('pointerup', up, true)
      w.el.classList.remove('sliding')
      if (moved) {
        w.dragged = Date.now()
        saveWins()
      }
    }
    addEventListener('pointermove', move, true)
    addEventListener('pointerup', up, true)
  })
  head.addEventListener('click', (e) => {
    if (e.target.closest('button') || Date.now() - (w.dragged || 0) < 300) return
    if (w.min) setMin(w, false)
  })
  head.addEventListener('dblclick', (e) => {
    if (e.target.closest('button') || w.x == null) return
    w.x = null
    layoutWins()
    saveWins()
  })
}

function renderWin(w, scroll) {
  const c = w.contact
  const name = c ? c.kickName : w.name || '…'
  const img = el('div', { class: 'avatar tiny' }, (name || '?')[0].toUpperCase())
  if (/^[A-Za-z0-9_-]{2,30}$/.test(name)) {
    avatar(name).then((u) => {
      if (u) img.replaceChildren(el('img', { src: u, alt: '' }))
    })
  }
  const p = w.presence || {}
  const seen = p.online ? T.online : p.lastSeen ? T.lastSeen(Date.now() / 1000 - p.lastSeen < 60 ? T.justNow : when(p.lastSeen)) : null
  const sub = c && !w.min ? [seen, c.kickVerified ? T.kickVerified : c.verified ? T.verified : T.e2e].filter(Boolean).join(' · ') : ''
  const mark = c ? (c.keyChanged ? svg('lock', 'warn') : c.verified || c.kickVerified ? svg('lock', 'ok') : null) : null
  const moreBtn = c && !w.min ? el('button', { class: 'icon sm', title: T.options }, svg('more')) : null
  if (moreBtn)
    moreBtn.addEventListener('click', () => {
      const r = moreBtn.getBoundingClientRect()
      chatMenu(r.right, r.bottom + 4, { ...c, identity: w.peer }, w, true)
    })
  const head = el(
    'header',
    { class: 'whead' + (w.unread ? ' flash' : '') },
    img,
    el('div', { class: 'titles' }, el('div', { class: 'title' }, el('span', { class: 'tname' }, name), mark, c && c.muted ? svg('belloff', 'flag') : null), sub ? el('div', { class: 'sub' }, sub) : null),
    w.unread ? el('span', { class: 'badge' }, w.unread > 99 ? '99+' : w.unread) : null,
    c && !w.min ? el('button', { class: 'icon sm' + (w.mode === 'safety' ? ' on' : ''), title: T.safety, onclick: () => { w.mode = w.mode === 'safety' ? 'chat' : 'safety'; renderWin(w, true) } }, svg('shield')) : null,
    moreBtn,
    el('button', { class: 'icon sm', title: w.min ? T.expand : T.minimize, onclick: () => setMin(w, !w.min) }, svg(w.min ? 'up' : 'min')),
    el('button', { class: 'icon sm', title: T.close, onclick: () => closeWin(w) }, svg('close')),
  )
  grab(w, head)
  w.el.className = 'win' + (w.min ? ' min' : '')
  layoutWins()
  if (w.min) {
    w.list = null
    return w.el.replaceChildren(head)
  }
  if (w.mode === 'note') {
    return w.el.replaceChildren(head, el('div', { class: 'wnote' + (w.note && w.note.bad ? ' bad' : '') }, w.note ? w.note.text : ''))
  }
  if (w.mode === 'key') {
    const input = el('input', { type: 'password', inputmode: 'numeric', maxlength: '4', placeholder: '• • • •', class: 'keyin', autocomplete: 'off' })
    const save = el('button', { class: 'primary', disabled: true }, T.keySave)
    input.addEventListener('input', () => {
      input.value = input.value.replace(/\D/g, '').slice(0, 4)
      save.disabled = input.value.length !== 4
    })
    const done = async (key) => {
      const r = await ask('contactKey', { peer: w.peer, key })
      if (r.contact) w.contact = r.contact
      w.mode = 'chat'
      renderWin(w, true)
    }
    save.addEventListener('click', () => done(input.value))
    input.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' && input.value.length === 4) done(input.value)
      if (e.key === 'Escape') { w.mode = 'chat'; renderWin(w, true) }
    })
    w.list = null
    w.el.replaceChildren(
      head,
      el(
        'div',
        { class: 'pad' },
        el('p', {}, T.keyEnterDesc(c.kickName)),
        input,
        save,
        el('button', { class: 'secondary', onclick: () => (c.hasKey ? done(null) : ((w.mode = 'chat'), renderWin(w, true))) }, c.hasKey ? T.keyForget : T.cancel),
      ),
    )
    setTimeout(() => input.focus(), 0)
    return
  }
  if (w.mode === 'safety') {
    const grid = el('div', { class: 'code' })
    ask('safety', { peer: w.peer }).then(({ code }) => grid.replaceChildren(...(code || '').split(' ').map((g) => el('span', {}, g))))
    w.list = null
    return w.el.replaceChildren(
      head,
      el(
        'div',
        { class: 'pad' },
        el('p', {}, T.safetyBody(c.kickName)),
        grid,
        el('button', {
          class: c.verified ? 'secondary' : 'primary',
          onclick: async () => {
            const r = await ask('verify', { peer: w.peer, on: !c.verified })
            if (r.contact) w.contact = r.contact
            w.mode = 'chat'
            renderWin(w, true)
          },
        }, c.verified ? T.unmarkVerified : T.markVerified),
      ),
    )
  }
  const list = el('div', { class: 'msgs' })
  if (!w.messages.length) list.append(el('div', { class: 'empty' }, T.noMessages))
  let prevDay = null
  let prev = null
  for (const m of w.messages) {
    const day = new Date(m.at * 1000).toDateString()
    if (day !== prevDay) {
      list.append(el('div', { class: 'day' }, dayLabel(m.at)))
      prevDay = day
      prev = null
    }
    const grouped = prev && prev.mine === m.mine && m.at - prev.at < 300
    // The status mark is one fixed-size icon whatever it says, so a second tick moves nothing.
    const st = m.status === 'pending' ? 'pending' : m.status === 'failed' ? 'failed' : m.status === 'delivered' || m.status === 'read' ? 'double' : 'single'
    const meta = el(
      'span',
      { class: 'when' + (m.status === 'failed' ? ' bad' : ''), title: m.status === 'failed' ? T.failed : null },
      time(m.at),
      m.mine ? tickSvg(st, m.status === 'read') : '',
    )
    const rich = richText(m.text)
    let quote = ''
    if (m.replyTo) {
      const q = w.messages.find((x) => x.id === m.replyTo)
      quote = el(
        'div',
        { class: 'quote' + (q && q.mine ? ' qmine' : '') },
        el('div', { class: 'qname' }, q ? (q.mine ? T.you.replace(/[:\s]+$/, '') : name) : ''),
        el('div', { class: 'qtext' }, q ? plainText(q.text) : T.replyMissing),
      )
    }
    const bubble = el('div', { class: 'bubble' + (rich.big && !quote ? ' big' : '') }, quote, el('span', { class: 'text' }, rich.nodes), rich.big && !quote ? '' : ghost(meta), meta)
    bubble.addEventListener('contextmenu', (e) => {
      e.preventDefault()
      messageMenu(e.clientX, e.clientY, w, m)
    })
    bubble.addEventListener('dblclick', () => c && !c.blocked && setReply(w, m))
    list.append(el('div', { class: 'msg ' + (m.mine ? 'mine' : 'theirs') + (grouped ? ' grouped' : '') }, bubble))
    prev = m
  }
  const keep = w.list && !scroll ? w.list.scrollTop : null
  // They ask strangers for a key and haven't written to me: enter it (else my messages are dropped).
  const needKey = c && c.keyRequired && !c.hasKey && !w.messages.some((m) => !m.mine)
  // They told me my key was wrong: a red line (and how many tries are left), first of all.
  const rejected = c && c.keyRejected != null
  const warn = rejected
    ? el('button', { class: 'warn bad', onclick: () => { if (c.keyRejected > 0) { w.mode = 'key'; renderWin(w, true) } } }, c.keyRejected > 0 ? T.keyWrong(c.keyRejected) : T.keyLocked(c.kickName))
    : needKey
      ? el('button', { class: 'warn', onclick: () => { w.mode = 'key'; renderWin(w, true) } }, T.keyNeeded(c.kickName))
      : c && c.keyChanged ? el('button', { class: 'warn', onclick: () => { w.mode = 'safety'; renderWin(w, true) } }, T.keyChanged(c.kickName)) : null
  const hadFocus = root.activeElement === w.ta
  const smile = el('button', { class: 'icon sm ebtn' + (w.emojiOpen ? ' on' : ''), title: T.emoji, onmousedown: (e) => e.preventDefault(), onclick: () => toggleEmoji(w) }, svg('smile'))
  const replyBar = w.reply
    ? el(
        'div',
        { class: 'replybar' },
        svg('reply'),
        el('div', { class: 'quote' + (w.reply.mine ? ' qmine' : '') }, el('div', { class: 'qname' }, w.reply.mine ? T.you.replace(/[:\s]+$/, '') : name), el('div', { class: 'qtext' }, plainText(w.reply.text))),
        el('button', { class: 'icon sm', title: T.cancel, onmousedown: (e) => e.preventDefault(), onclick: () => setReply(w, null) }, svg('close')),
      )
    : ''
  const bottom =
    c && c.blocked
      ? el('div', { class: 'blockedbar' }, el('span', {}, T.blockedBar), el('button', { class: 'pchip', onclick: () => ask('block', { peer: w.peer, on: false }) }, T.unblock))
      : el('div', { class: 'compose' }, smile, w.ta, el('button', { class: 'send', onclick: () => sendFrom(w) }, svg('arrow')))
  w.el.replaceChildren(head, warn || '', list, c && !c.blocked && w.emojiOpen ? emojiPanel(w).box : '', c && !c.blocked ? replyBar : '', bottom)
  w.list = list
  if (scroll || keep == null) list.scrollTop = list.scrollHeight
  else list.scrollTop = keep
  if (hadFocus) w.ta.focus()
}

let emojiRecent = []
chrome.storage.local
  .get('kcmEmojiRecent')
  .then((r) => {
    if (Array.isArray(r.kcmEmojiRecent)) emojiRecent = r.kcmEmojiRecent.filter((x) => typeof x === 'string').slice(0, 32)
  })
  .catch(() => {})
function rememberEmoji(e) {
  emojiRecent = [e, ...emojiRecent.filter((x) => x !== e)].slice(0, 32)
  chrome.storage.local.set({ kcmEmojiRecent: emojiRecent }).catch(() => {})
}

/** A window's emoji panel over its field (made once, kept across its renders): search, groups, grid. */
function emojiPanel(w) {
  if (w.emo) return w.emo
  const keep = (e) => e.preventDefault() // the field keeps its focus and cursor
  const search = el('input', { class: 'esearch', placeholder: T.emojiSearch, spellcheck: 'false', autocomplete: 'off' })
  const tabs = el('div', { class: 'etabs' })
  const grid = el('div', { class: 'egrid' })
  const box = el('div', { class: 'emo' }, search, tabs, grid)
  let tab = 1
  // An item: a Unicode emoji (a string), or one of Kick's ({ id, name }: its name goes in as a word).
  const put = (s) => {
    const ta = w.ta
    const a = ta.selectionStart ?? ta.value.length
    const b = ta.selectionEnd ?? a
    ta.setRangeText(s, a, b, 'end')
    ta.dispatchEvent(new Event('input'))
  }
  const pick = (it) => {
    if (typeof it === 'string') {
      put(it)
      return rememberEmoji(it)
    }
    const ta = w.ta
    const a = ta.selectionStart ?? ta.value.length
    put((a > 0 && !/\s/.test(ta.value[a - 1]) ? ' ' : '') + it.name + ' ')
    rememberEmoji(`[emote:${it.id}:${it.name}]`)
  }
  const decode = (s) => {
    const m = /^\[emote:(\d{1,18}):([A-Za-z0-9_]{1,64})\]$/.exec(s)
    return m ? { id: m[1], name: m[2] } : s
  }
  const cell = (it) =>
    typeof it === 'string'
      ? el('button', { class: 'ecell', onmousedown: keep, onclick: () => pick(it) }, it)
      : el('button', { class: 'ecell', title: it.name, onmousedown: keep, onclick: () => pick(it) }, el('img', { src: emoteUrl(it.id), alt: it.name, draggable: 'false' }))
  let all = []
  const show = () => {
    const q = search.value.trim()
    tabs.querySelectorAll('button').forEach((b, i) => b.classList.toggle('on', !q && i === tab))
    const ql = q.toLowerCase()
    const list = q
      ? [...(kickSets || []).flatMap((s) => s.emotes).filter((e) => e.name.toLowerCase().includes(ql)), ...searchEmoji(q)]
      : all[tab].items()
    grid.replaceChildren(...list.map(cell))
    if (!list.length) grid.append(el('div', { class: 'enone' }, q ? T.emojiNone : T.emojiRecentEmpty))
    grid.scrollTop = 0
  }
  const buildTabs = () => {
    all = [
      { icon: '🕘', key: 'recent', items: () => emojiRecent.map(decode) },
      ...(kickSets || []).map((s) => ({ icon: s.emotes[0], key: s.key, items: () => s.emotes })),
      ...GROUPS.map((g) => ({ icon: g.items[0] ? g.items[0].e : '?', key: g.key, items: () => g.items.map((x) => x.e) })),
    ]
    tabs.replaceChildren(
      ...all.map((t, i) =>
        el(
          'button',
          { title: T.emojiGroups[t.key] || t.key, onmousedown: keep, onclick: () => { tab = i; search.value = ''; show() } },
          typeof t.icon === 'string' ? t.icon : el('img', { src: emoteUrl(t.icon.id), alt: '', draggable: 'false' }),
        ),
      ),
    )
  }
  buildTabs()
  // Kick's tabs come in once known (right after the recent ones).
  loadKickEmotes().then((sets) => {
    if (!sets || !sets.length) return
    const shift = sets.length
    buildTabs()
    if (tab > 0) tab += shift
    show()
  })
  search.addEventListener('input', show)
  search.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') toggleEmoji(w, false)
  })
  w.emo = {
    box,
    open() {
      tab = emojiRecent.length ? 0 : tab || 1 + (kickSets ? kickSets.length : 0)
      search.value = ''
      show()
    },
  }
  return w.emo
}
function toggleEmoji(w, force) {
  w.emojiOpen = force ?? !w.emojiOpen
  if (w.emojiOpen) emojiPanel(w).open()
  renderWin(w, false)
  w.ta.focus()
}

function saveWins() {
  const list = [...wins.values()].filter((w) => w.peer).map((w) => ({ peer: w.peer, min: w.min, x: w.x }))
  ask('wins', { set: list })
}
async function restoreWins() {
  await refreshState()
  if (!state.linked || state.removed) return
  const r = await ask('wins')
  for (const x of (r && r.list) || []) {
    if (!wins.has(x.peer)) await openChat(x.peer, { min: !!x.min, x: Number.isFinite(x.x) ? x.x : null })
  }
}

// "Online" fades on its own when no word comes: the open windows' headers are read again now and then.
setInterval(async () => {
  if (document.visibilityState !== 'visible') return
  for (const w of wins.values()) {
    if (!w.peer || w.min) continue
    const p = await ask('presence', { peer: w.peer })
    const old = w.presence || {}
    if (wins.get(w.key) === w && (old.online !== p.online || old.lastSeen !== p.lastSeen)) {
      w.presence = p
      renderWin(w, false)
    }
  }
}, 60_000)

function time(at) {
  return new Date(at * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
}
function dayLabel(at) {
  const d = new Date(at * 1000)
  const today = new Date()
  const y = new Date(Date.now() - 86400000)
  if (d.toDateString() === today.toDateString()) return T.today
  if (d.toDateString() === y.toDateString()) return T.yesterday
  return d.toLocaleDateString([], { day: 'numeric', month: 'short', year: d.getFullYear() === today.getFullYear() ? undefined : 'numeric' })
}
function when(at) {
  const d = new Date(at * 1000)
  return d.toDateString() === new Date().toDateString() ? time(at) : d.toLocaleDateString([], { day: 'numeric', month: 'short' })
}

function svg(name, cls = '') {
  const paths = {
    back: '<path d="M15 5l-7 7 7 7"/>',
    close: '<path d="M6 6l12 12M18 6L6 18"/>',
    arrow: '<path d="M5 12h13M13 6l6 6-6 6"/>',
    lock: '<path d="M7 10V7a5 5 0 0 1 10 0v3"/><rect x="4.5" y="10" width="15" height="11" rx="3"/>',
    shield: '<path d="M12 3l7 3v5c0 5-3.5 8.5-7 10-3.5-1.5-7-5-7-10V6z"/><path d="M9 12l2 2 4-4"/>',
    smile: '<circle cx="12" cy="12" r="9"/><path d="M8.5 14.2a4.6 4.6 0 0 0 7 0"/><path d="M9.2 9.6h.01M14.8 9.6h.01" stroke-width="2.6"/>',
    min: '<path d="M6 12h12"/>',
    more: '<circle cx="12" cy="5.5" r="1.4" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.4" fill="currentColor" stroke="none"/><circle cx="12" cy="18.5" r="1.4" fill="currentColor" stroke="none"/>',
    pin: '<path d="M9 3.5h6l-1 5.5 3.5 3.5v1.5h-11V12.5L10 9z"/><path d="M12 14v6.5"/>',
    bell: '<path d="M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 1.5h-15z"/><path d="M10 20.5a2 2 0 0 0 4 0"/>',
    belloff: '<path d="M6 16.5V11a6 6 0 0 1 12 0v5.5l1.5 1.5h-15z"/><path d="M10 20.5a2 2 0 0 0 4 0"/><path d="M3.5 3.5l17 17"/>',
    sound: '<path d="M4 9.5h3.5L12 6v12l-4.5-3.5H4z"/><path d="M15.5 9a4 4 0 0 1 0 6M18 6.5a7.5 7.5 0 0 1 0 11"/>',
    user: '<circle cx="12" cy="8" r="4"/><path d="M4.5 20.5a7.5 7.5 0 0 1 15 0"/>',
    msgx: '<path d="M5 4h14a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-8l-5 4v-4H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z"/><path d="M9.5 8l5 5M14.5 8l-5 5"/>',
    block: '<circle cx="12" cy="12" r="8.5"/><path d="M6 6l12 12"/>',
    trash: '<path d="M4 7h16M9 7V4.5h6V7M6.5 7l1 13h9l1-13"/>',
    reply: '<path d="M10 7l-6 5 6 5"/><path d="M4 12h10a6 6 0 0 1 6 6v1"/>',
    copy: '<rect x="8" y="8" width="12" height="12" rx="2.5"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>',
    key: '<circle cx="8" cy="15" r="4"/><path d="M11 12l8-8M16 7l3 3"/>',
    check: '<path d="M5 12.5l4.5 4.5L19 7.5"/>',
    dot: '<circle cx="12" cy="12" r="4.5" fill="currentColor" stroke="none"/>',
    up: '<path d="M6 15l6-6 6 6"/>',
    chev: '<path d="M9 6l6 6-6 6"/>',
    gear: '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06A1.65 1.65 0 0 0 4.68 15a1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06A1.65 1.65 0 0 0 9 4.68a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06A1.65 1.65 0 0 0 19.4 9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>',
  }
  const s = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
  s.setAttribute('viewBox', '0 0 24 24')
  if (cls) s.setAttribute('class', cls)
  s.innerHTML = paths[name]
  return s
}

/** An invisible copy of a bubble's time: keeps exactly its room on the last line. */
function ghost(meta) {
  const g = meta.cloneNode(true)
  g.classList.add('ghost')
  g.removeAttribute('title')
  g.setAttribute('aria-hidden', 'true')
  return g
}

/** A sent message's status mark, all in the same box: ◷ pending, ✓ sent, ✓✓ delivered/read, ! failed. */
function tickSvg(kind, read) {
  const paths = {
    pending: '<circle cx="9" cy="6.5" r="4.6"/><path d="M9 4.2v2.5l1.7 1.1"/>',
    single: '<path d="M4.6 6.6l2.9 2.9 6-6.2"/>',
    double: '<path d="M1.6 6.6l2.9 2.9 6-6.2"/><path d="M8.1 9l.5.5 6-6.2"/>',
    failed: '<circle cx="9" cy="6.5" r="4.9"/><path d="M9 4v3"/><path d="M9 9.1v.01" stroke-width="2"/>',
  }
  const s = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
  s.setAttribute('viewBox', '0 0 17 13')
  s.setAttribute('class', 'tick' + (read ? ' read' : ''))
  s.innerHTML = paths[kind]
  return s
}

/** The top bar button: plain, like the site's own. */
function NAV_CSS() {
  return `
:host { all: initial; }
.nav { position: relative; width: 36px; height: 36px; margin: 0 4px; display: grid; place-items: center; border: 0; border-radius: 8px;
  background: transparent; color: rgba(255,255,255,.88); cursor: pointer; transition: background .15s ease, color .15s ease; }
.nav:hover, .nav.on { background: rgba(255,255,255,.08); color: #fff; }
.nav.has { color: #53FC18; }
.nav svg { width: 21px; height: 21px; fill: none; stroke: currentColor; stroke-width: 1.7; stroke-linecap: round; stroke-linejoin: round; }
.nav .count:empty { display: none; }
.nav .count { position: absolute; top: 1px; right: 0; min-width: 16px; height: 16px; padding: 0 4px; border-radius: 8px; box-sizing: border-box;
  background: #53FC18; color: #0B0C0E; font: 700 10px/16px Inter, ui-sans-serif, system-ui, sans-serif; text-align: center; }
`
}

function CSS() {
  const WIN_W_CSS = 328
  return `
:host { all: initial; }
* { box-sizing: border-box; font-family: Inter, ui-sans-serif, system-ui, -apple-system, "Segoe UI", Roboto, sans-serif; }
svg { width: 18px; height: 18px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; flex: none; }
svg.ok { color: #53FC18; width: 13px; height: 13px; }
svg.warn { color: #FFC857; width: 13px; height: 13px; }
button { font: inherit; color: inherit; background: none; border: 0; cursor: pointer; }
.fab { position: fixed; left: 18px; bottom: 18px; z-index: 2147483600; width: 44px; height: 44px; border-radius: 22px;
  display: grid; place-items: center; color: #E6FFFFFF; color: rgba(255,255,255,.9);
  background: rgba(20,21,25,.72); backdrop-filter: blur(18px) saturate(1.4); -webkit-backdrop-filter: blur(18px) saturate(1.4);
  border: 1px solid rgba(255,255,255,.10); box-shadow: 0 8px 28px rgba(0,0,0,.35); transition: transform .18s ease, background .18s ease; }
.fab:hover { transform: translateY(-1px); background: rgba(28,29,34,.82); }
.fab.has { color: #53FC18; }
.fab .count:empty { display: none; }
.fab .count { position: absolute; top: -3px; right: -3px; min-width: 18px; height: 18px; padding: 0 5px; border-radius: 9px;
  background: #53FC18; color: #0B0C0E; font-size: 11px; font-weight: 700; display: grid; place-items: center; }
.panel { position: fixed; left: 18px; bottom: 72px; z-index: 2147483600; width: 360px; height: min(580px, calc(100vh - 100px));
  display: flex; flex-direction: column; color: #fff; border-radius: 18px; overflow: hidden;
  background: rgba(14,15,18,.86); backdrop-filter: blur(24px) saturate(1.5); -webkit-backdrop-filter: blur(24px) saturate(1.5);
  border: 1px solid rgba(255,255,255,.09); box-shadow: 0 24px 60px rgba(0,0,0,.5); animation: rise .2s cubic-bezier(.3,0,.1,1); }
.panel[hidden], .fab[hidden] { display: none; }
.panel.docked { left: auto; bottom: auto; height: min(600px, calc(100vh - 90px)); transform-origin: top right; animation: drop .18s cubic-bezier(.3,0,.1,1); }
@keyframes drop { from { opacity: 0; transform: translateY(-6px) scale(.98); } to { opacity: 1; transform: none; } }
@keyframes rise { from { opacity: 0; transform: translateY(8px) scale(.98); } to { opacity: 1; transform: none; } }
.view { display: flex; flex-direction: column; height: 100%; min-height: 0; }
header { display: flex; align-items: center; gap: 6px; padding: 12px 10px 10px 16px; border-bottom: 1px solid rgba(255,255,255,.07); }
header .titles { flex: 1; min-width: 0; }
header .title { font-size: 15.5px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
header .sub { font-size: 12px; color: #8C9099; margin-top: 2px; }
.icon { width: 34px; height: 34px; border-radius: 17px; display: grid; place-items: center; color: rgba(255,255,255,.75); }
.icon:hover { background: rgba(255,255,255,.07); color: #fff; }
.pad { padding: 14px 18px; overflow: auto; }
p { margin: 0 0 12px; font-size: 13.5px; line-height: 1.5; color: rgba(255,255,255,.78); }
.muted { color: #8C9099; } .small { font-size: 12px; }
.qr { width: 196px; height: 196px; margin: 6px auto 14px; padding: 10px; background: #fff; border-radius: 14px; }
.qr svg { width: 100%; height: 100%; stroke: none; }
.row-between { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
.wait { font-size: 12px; color: #53FC18; }
.mono { font-family: ui-monospace, Consolas, monospace; font-size: 12px; }
.box { padding: 10px 14px; border-radius: 14px; background: rgba(255,255,255,.06); border: 1px solid rgba(255,255,255,.06); margin-bottom: 8px; display: flex; }
.box textarea { resize: none; }
.pad .field { margin-bottom: 8px; }
.keytext { word-break: break-all; color: rgba(255,255,255,.6); margin: 8px 0; max-height: 52px; overflow: hidden; }
.or { margin-top: 14px; }
.primary:disabled { opacity: .6; }
.primary, .secondary { width: 100%; height: 42px; border-radius: 21px; font-size: 14px; font-weight: 600; margin-top: 6px; }
.primary { background: #53FC18; color: #0B0C0E; } .primary:hover { background: #6BFF36; }
.secondary { background: rgba(255,255,255,.08); color: #fff; }
.newchat { padding: 12px 14px 6px; }
.field { display: flex; align-items: center; height: 42px; padding: 0 4px 0 14px; border-radius: 21px; background: rgba(255,255,255,.06); border: 1px solid rgba(255,255,255,.06); }
.field:focus-within { border-color: rgba(83,252,24,.45); }
input, textarea { flex: 1; min-width: 0; background: none; border: 0; outline: 0; color: #fff; font-size: 14px; }
input::placeholder, textarea::placeholder { color: rgba(255,255,255,.4); }
.send { width: 34px; height: 34px; border-radius: 17px; background: #53FC18; color: #0B0C0E; display: grid; place-items: center; flex: none; }
.send svg { stroke-width: 2.2; }
.err { font-size: 12.5px; color: #FF8A80; padding: 8px 6px 0; } .err[hidden] { display: none; }
.field[hidden], .keytext[hidden] { display: none; }
.chip { margin-top: 10px; display: inline-flex; align-items: center; gap: 6px; height: 30px; padding: 0 12px; border-radius: 15px; font-size: 12.5px;
  color: #53FC18; background: rgba(83,252,24,.10); } .chip svg { width: 14px; height: 14px; }
.list { flex: 1; overflow: auto; padding: 6px 0; min-height: 0; }
.empty { text-align: center; color: #8C9099; font-size: 13px; padding: 36px 24px; }
.conv { width: 100%; display: flex; align-items: center; gap: 12px; padding: 9px 16px; text-align: left; }
.conv:hover { background: rgba(255,255,255,.04); }
.avatar { width: 42px; height: 42px; border-radius: 21px; flex: none; display: grid; place-items: center; overflow: hidden;
  background: rgba(83,252,24,.14); color: #53FC18; font-weight: 700; font-size: 16px; }
.avatar img { width: 100%; height: 100%; object-fit: cover; }
.meta { flex: 1; min-width: 0; }
.line { display: flex; align-items: center; gap: 6px; }
.line + .line { margin-top: 3px; }
.name { flex: 1; min-width: 0; font-size: 14.5px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.time { font-size: 11.5px; color: #8C9099; }
.preview { flex: 1; min-width: 0; font-size: 13px; color: #8C9099; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.unread .preview { color: rgba(255,255,255,.9); } .unread .time { color: #53FC18; }
.badge { min-width: 20px; height: 20px; padding: 0 6px; border-radius: 10px; background: #53FC18; color: #0B0C0E; font-size: 11px; font-weight: 700; display: grid; place-items: center; }
footer { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: 8px; padding: 10px 16px 12px; font-size: 12px; color: #8C9099; border-top: 1px solid rgba(255,255,255,.07); }
.link { color: rgba(255,255,255,.6); font-size: 12px; } .link:hover { color: #FF8A80; }
.warn { display: block; width: 100%; text-align: left; padding: 10px 16px; font-size: 12.5px; line-height: 1.4; color: #FFC857; background: rgba(255,200,87,.10); }
.msgs { flex: 1; overflow: auto; padding: 8px 12px; min-height: 0; display: flex; flex-direction: column; }
.day { align-self: center; margin: 10px 0 4px; padding: 2px 10px; border-radius: 10px; font-size: 11.5px; color: #8C9099; background: rgba(255,255,255,.05); }
.msg { display: flex; margin-top: 6px; } .msg.grouped { margin-top: 2px; }
.msg.mine { justify-content: flex-end; }
.bubble { position: relative; max-width: 78%; min-width: 0; padding: 6px 10px 7px 11px; border-radius: 16px; font-size: 14px; line-height: 1.38; white-space: pre-wrap; overflow-wrap: anywhere; }
.mine .bubble { background: rgba(83,252,24,.17); }
.theirs .bubble { background: rgba(255,255,255,.075); }
.msg.mine:not(.grouped) .bubble { border-top-right-radius: 6px; }
.msg.theirs:not(.grouped) .bubble { border-top-left-radius: 6px; }
/* The time sits at the bottom right; its ghost keeps room for it on the last line (it wraps under when that is full). */
.when.ghost { position: static; visibility: hidden; margin-left: 10px; vertical-align: baseline; }
.when { position: absolute; right: 9px; bottom: 5px; display: inline-flex; align-items: center; gap: 3px; font-size: 10.5px; line-height: 1;
  color: rgba(255,255,255,.5); white-space: nowrap; font-variant-numeric: tabular-nums; pointer-events: auto; }
.when.bad { color: #FF6B6B; }
.when .tick { width: 17px; height: 13px; flex: none; fill: none; stroke: currentColor; stroke-width: 1.5; stroke-linecap: round; stroke-linejoin: round; }
.when .tick.read { color: #53FC18; }
.opts { padding: 4px 16px 6px; margin-top: 8px; border-top: 1px solid rgba(255,255,255,.07); }
.label { padding: 10px 16px 2px; font-size: 11.5px; font-weight: 600; letter-spacing: .04em; text-transform: uppercase; color: #8C9099; }
.rdesc { padding: 0 16px 6px; font-size: 11.5px; line-height: 1.35; color: #8C9099; }
.req { margin: 4px 12px 8px; padding: 10px 12px; border-radius: 14px; background: rgba(255,255,255,.05); border: 1px solid rgba(255,255,255,.06); }
.req .line { gap: 10px; }
.avatar.small { width: 34px; height: 34px; border-radius: 17px; font-size: 14px; }
.req .name { display: block; }
.unproven { font-size: 11.5px; color: #FFC857; margin-top: 1px; } .unproven.proven { color: #53FC18; }
.rtext { margin: 8px 0; font-size: 13px; line-height: 1.4; color: rgba(255,255,255,.88); white-space: pre-wrap; overflow-wrap: anywhere;
  display: -webkit-box; -webkit-line-clamp: 4; -webkit-box-orient: vertical; overflow: hidden; }
.rbtns { display: flex; gap: 8px; }
.rbtns button { height: 36px; border-radius: 18px; font-size: 13px; margin-top: 0; }
.bio { margin: 10px 12px 4px; padding: 12px; border-radius: 14px; background: rgba(255,255,255,.05); border: 1px solid rgba(255,255,255,.06); }
.bio[hidden] { display: none; }
.bio .odesc { display: block; font-size: 11.5px; color: #8C9099; line-height: 1.35; margin: 4px 0 8px; }
.bio .otitle { font-size: 13px; color: #fff; }
.biostate { font-size: 11.5px; color: #8C9099; } .biostate.ok { color: #53FC18; }
.biocode { text-align: center; padding: 8px; margin-bottom: 8px; border-radius: 10px; background: rgba(255,255,255,.05); cursor: pointer;
  font: 600 16px/1.5 ui-monospace, "Cascadia Mono", Consolas, monospace; letter-spacing: .06em; color: #53FC18; user-select: all; }
.opt { display: flex; align-items: center; gap: 12px; padding: 8px 0; cursor: pointer; }
.opt .texts { flex: 1; display: flex; flex-direction: column; gap: 2px; }
.opt .otitle { font-size: 13px; color: #fff; }
.opt .odesc { font-size: 11.5px; color: #8C9099; line-height: 1.35; }
.olabel { font-size: 12.5px; color: rgba(255,255,255,.92); font-weight: 600; margin: 10px 0 2px; }
.opt input[type=radio] { accent-color: #53FC18; width: 16px; height: 16px; flex: none; }
.keyrow { display: flex; align-items: center; justify-content: space-between; gap: 10px; padding: 4px 0 8px; }
.keyval { font: 700 22px/1 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; letter-spacing: .06em; color: #53FC18; background: rgba(255,255,255,.06);
  border: 1px solid rgba(255,255,255,.08); border-radius: 12px; padding: 9px 14px; cursor: pointer; position: relative; }
.keyval[data-copied]::after { content: attr(title); position: absolute; left: 50%; top: -22px; transform: translateX(-50%); font: 600 11px/1 system-ui, sans-serif;
  color: #0B0C0E; background: #53FC18; padding: 4px 7px; border-radius: 8px; letter-spacing: 0; }
.keynew { font-size: 12.5px; color: rgba(255,255,255,.85); background: rgba(255,255,255,.07); border-radius: 16px; padding: 8px 14px; }
.keynew:hover { background: rgba(255,255,255,.12); }
.keyin { width: 100%; height: 52px; box-sizing: border-box; text-align: center; font: 700 24px/1 ui-monospace, Consolas, monospace; letter-spacing: .5em;
  color: #fff; background: rgba(255,255,255,.06); border: 1px solid rgba(255,255,255,.1); border-radius: 14px; outline: none; margin: 4px 0 8px; }
.keyin:focus { border-color: rgba(83,252,24,.55); }
.opt input { appearance: none; width: 34px; height: 20px; border-radius: 10px; background: rgba(255,255,255,.14); position: relative; cursor: pointer; flex: none; transition: background .15s; margin: 0; }
.opt input::after { content: ''; position: absolute; top: 3px; left: 3px; width: 14px; height: 14px; border-radius: 50%; background: #fff; transition: transform .15s; }
.opt input:checked { background: #53FC18; }
.opt input:checked::after { transform: translateX(14px); background: #0B0C0E; }
.compose { display: flex; align-items: flex-end; gap: 8px; padding: 8px 10px 10px; border-top: 1px solid rgba(255,255,255,.07); }
.compose textarea { resize: none; max-height: 120px; padding: 11px 14px; border-radius: 20px; background: rgba(255,255,255,.06); line-height: 1.35; }
.compose .send { width: 40px; height: 40px; border-radius: 20px; }
.code { display: grid; grid-template-columns: repeat(3, 1fr); gap: 4px; padding: 12px; margin: 4px 0 14px; border-radius: 14px; background: rgba(255,255,255,.05); }
.code span { text-align: center; font: 600 18px/1.9 ui-monospace, "Cascadia Mono", Consolas, monospace; letter-spacing: .08em; }
.settings .bio { margin-top: 12px; }
.settings .opts { border-top: 0; margin-top: 0; padding-top: 0; }
.group { margin: 0 12px 12px; border-radius: 14px; overflow: hidden; background: rgba(255,255,255,.05); border: 1px solid rgba(255,255,255,.06); }
.sitem { width: 100%; display: flex; align-items: center; justify-content: space-between; padding: 12px 14px; font-size: 13.5px; text-align: left; color: #fff; }
.sitem + .sitem { border-top: 1px solid rgba(255,255,255,.06); }
.sitem:hover { background: rgba(255,255,255,.04); }
.sitem svg { width: 15px; height: 15px; color: #8C9099; }
.sitem.danger { color: #FF8A80; }
.win { position: fixed; bottom: 0; z-index: 2147483100; width: ${WIN_W_CSS}px; height: min(440px, calc(100vh - 120px)); display: flex; flex-direction: column; color: #fff; overflow: hidden;
  border-radius: 14px 14px 0 0; background: rgba(14,15,18,.92); backdrop-filter: blur(24px) saturate(1.5); -webkit-backdrop-filter: blur(24px) saturate(1.5);
  border: 1px solid rgba(255,255,255,.09); border-bottom: 0; box-shadow: 0 12px 40px rgba(0,0,0,.45); transition: left .2s cubic-bezier(.3,0,.1,1);
  animation: rise .18s cubic-bezier(.3,0,.1,1); }
.win.sliding { transition: none; }
.win.min { width: 240px; height: auto; }
.whead { gap: 8px; padding: 7px 6px 7px 10px; cursor: ew-resize; user-select: none; }
.win.min .whead { border-bottom: 0; }
.whead .title { display: flex; align-items: center; gap: 5px; font-size: 14px; }
.whead .tname { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.whead .sub { font-size: 11px; margin-top: 1px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
.whead.flash { background: rgba(83,252,24,.10); }
.whead .badge { flex: none; }
.icon.sm { width: 28px; height: 28px; border-radius: 14px; flex: none; }
.icon.sm svg { width: 16px; height: 16px; }
.icon.on { color: #53FC18; }
.avatar.tiny { width: 28px; height: 28px; border-radius: 14px; font-size: 12px; }
.wnote { flex: 1; display: grid; place-items: center; padding: 24px; text-align: center; font-size: 13px; line-height: 1.45; color: #8C9099; }
.wnote.bad { color: #FF8A80; }
.win .pad { flex: 1; }
.win .compose textarea { padding: 9px 13px; border-radius: 18px; }
.win .compose .send { width: 36px; height: 36px; border-radius: 18px; }
.win .compose { align-items: flex-end; gap: 6px; padding-left: 6px; }
.ebtn { width: 36px; height: 36px; border-radius: 18px; color: rgba(255,255,255,.6); }
.ebtn svg { width: 20px; height: 20px; }
.ebtn.on { color: #53FC18; }
.emo { flex: none; height: 232px; display: flex; flex-direction: column; border-top: 1px solid rgba(255,255,255,.07); background: rgba(255,255,255,.02); }
.esearch { flex: none; height: 32px; margin: 8px 10px 4px; padding: 0 12px; border-radius: 16px; background: rgba(255,255,255,.06); font-size: 13px; }
.etabs { flex: none; display: flex; gap: 2px; padding: 2px 8px 4px; overflow-x: auto; scrollbar-width: none; }
.etabs::-webkit-scrollbar { display: none; }
.etabs button { flex: none; width: 30px; height: 28px; border-radius: 8px; font-size: 16px; line-height: 28px; opacity: .55; filter: grayscale(.4); transition: opacity .12s, background .12s; }
.etabs button:hover { opacity: .9; }
.etabs button.on { opacity: 1; filter: none; background: rgba(83,252,24,.12); }
.egrid { flex: 1; min-height: 0; overflow-y: auto; padding: 4px 8px 8px; display: grid; grid-template-columns: repeat(auto-fill, minmax(36px, 1fr)); align-content: start; }
.ecell { height: 36px; border-radius: 9px; font-size: 22px; line-height: 36px; font-family: "Segoe UI Emoji", "Apple Color Emoji", "Noto Color Emoji", sans-serif; }
.ecell:hover { background: rgba(255,255,255,.08); }
.ecell img { width: 26px; height: 26px; object-fit: contain; vertical-align: middle; }
.etabs button img { width: 20px; height: 20px; object-fit: contain; vertical-align: middle; }
.bubble img.emote { height: 1.7em; width: auto; max-width: 112px; vertical-align: middle; margin: -3px 1px; }
.bubble.big { background: none !important; padding: 2px 0 0; }
.bubble.big img.emote { height: 56px; margin: 0 2px; }
.bubble.big .when { position: static; display: flex; justify-content: flex-end; margin: 3px 2px 0; }
.conv { position: relative; cursor: pointer; outline: none; }
.conv:focus-visible { background: rgba(255,255,255,.06); }
.conv .cmore { width: 24px; height: 24px; margin: -4px -6px -4px 0; opacity: 0; transition: opacity .12s; }
.conv:hover .cmore, .conv:focus-within .cmore { opacity: 1; }
svg.flag { width: 14px; height: 14px; color: #8C9099; }
.badge.grey { background: rgba(255,255,255,.22); color: #fff; }
.badge.dot { min-width: 12px; width: 12px; height: 12px; padding: 0; }
.unread.muted-c .time { color: #8C9099; }
.whead svg.flag { width: 13px; height: 13px; }
.warn.bad { color: #FF8A80; background: rgba(255,90,80,.11); }
.pmenu { position: fixed; z-index: 2147483640; min-width: 216px; max-width: 280px; padding: 6px; border-radius: 14px; color: #fff;
  background: rgba(22,23,27,.9); backdrop-filter: blur(22px) saturate(1.5); -webkit-backdrop-filter: blur(22px) saturate(1.5);
  border: 1px solid rgba(255,255,255,.10); box-shadow: 0 14px 40px rgba(0,0,0,.5); animation: pop .12s cubic-bezier(.3,0,.1,1); }
@keyframes pop { from { opacity: 0; transform: scale(.97); } to { opacity: 1; transform: none; } }
.pitem { width: 100%; display: flex; align-items: center; gap: 10px; height: 34px; padding: 0 10px; border-radius: 9px; font-size: 13px; text-align: left; }
.pitem span:first-of-type { flex: 1; }
.pitem svg, .plabel svg { width: 16px; height: 16px; color: rgba(255,255,255,.7); }
.pitem:hover { background: rgba(255,255,255,.07); }
.pitem.danger, .pitem.danger svg { color: #FF8A80; }
.pitem.danger:hover { background: rgba(255,90,80,.10); }
.psep { height: 1px; margin: 5px 6px; background: rgba(255,255,255,.07); }
.pgroup { padding: 4px 10px 6px; }
.plabel { display: flex; align-items: center; gap: 10px; height: 26px; font-size: 13px; }
.pchips { display: flex; gap: 5px; margin: 4px 0 0 26px; }
.pchip { height: 26px; padding: 0 10px; border-radius: 13px; font-size: 12px; background: rgba(255,255,255,.07); color: #fff; white-space: nowrap; }
.pchip:hover { background: rgba(83,252,24,.16); color: #53FC18; }
.ptoggle { flex: none; position: relative; width: 28px; height: 16px; border-radius: 8px; background: rgba(255,255,255,.18); transition: background .15s; }
.ptoggle::after { content: ''; position: absolute; top: 2px; left: 2px; width: 12px; height: 12px; border-radius: 6px; background: #fff; transition: transform .15s; }
.ptoggle.on { background: #53FC18; } .ptoggle.on::after { transform: translateX(12px); background: #0B0C0E; }
.shade { position: fixed; inset: 0; z-index: 2147483645; display: grid; place-items: center; background: rgba(0,0,0,.45); animation: fade .15s ease; }
@keyframes fade { from { opacity: 0; } to { opacity: 1; } }
.cbox { width: min(340px, calc(100vw - 32px)); padding: 20px 20px 16px; border-radius: 18px; color: #fff;
  background: rgba(22,23,27,.92); backdrop-filter: blur(24px) saturate(1.5); -webkit-backdrop-filter: blur(24px) saturate(1.5);
  border: 1px solid rgba(255,255,255,.10); box-shadow: 0 24px 60px rgba(0,0,0,.55); animation: pop .15s cubic-bezier(.3,0,.1,1); }
.ctitle { font-size: 16px; font-weight: 600; margin-bottom: 8px; }
.cbox p { color: rgba(255,255,255,.7); font-size: 13px; }
.cbtns { display: flex; gap: 8px; margin-top: 4px; }
.cbtns .secondary { margin: 0; flex: 1; height: 38px; }
.redbtn { flex: 1; height: 38px; border-radius: 19px; font-size: 14px; font-weight: 600; background: #FF5A50; color: #fff; outline: none; }
.redbtn:hover, .redbtn:focus-visible { background: #FF6E65; }
.quote { min-width: 0; margin: 1px 0 5px; padding: 4px 8px; border-left: 3px solid #8AB4FF; border-radius: 6px; background: rgba(0,0,0,.18); font-size: 12px; line-height: 1.3; white-space: normal; }
.quote.qmine { border-left-color: #53FC18; }
.qname { font-weight: 600; color: #8AB4FF; } .qmine .qname { color: #53FC18; }
.qtext { color: rgba(255,255,255,.7); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.replybar { flex: none; display: flex; align-items: center; gap: 8px; padding: 8px 6px 0 12px; border-top: 1px solid rgba(255,255,255,.07); }
.replybar > svg { width: 16px; height: 16px; color: #53FC18; }
.replybar .quote { flex: 1; margin: 0; }
.replybar + .compose { border-top: 0; }
.blockedbar { flex: none; display: flex; align-items: center; justify-content: space-between; gap: 8px; padding: 12px 14px; border-top: 1px solid rgba(255,255,255,.07); font-size: 12.5px; color: #8C9099; }
.enone { grid-column: 1 / -1; padding: 28px 12px; text-align: center; font-size: 12.5px; color: #8C9099; }
::-webkit-scrollbar { width: 8px; } ::-webkit-scrollbar-thumb { background: rgba(255,255,255,.12); border-radius: 4px; }
`
}

// A notification opened kick.com for a conversation, or the toolbar button asked for the panel.
const hash = location.hash
// Done with it: a reload doesn't ask again.
if (hash.startsWith('#kciktv-')) history.replaceState(history.state, '', location.pathname + location.search)
restoreWins().then(() => {
  if (hash.startsWith('#kciktv-chat=')) openChat(decodeURIComponent(hash.slice('#kciktv-chat='.length)))
  else if (hash === '#kciktv-open') {
    screen = { name: 'list' }
    toggle(true)
  }
})
