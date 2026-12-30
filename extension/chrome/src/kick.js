// Small kick.com rules both the worker and the page script use.

/** Kick's default picture for someone without one: picked by the name's Java-style hash (as the apps do). */
export function defaultAvatar(name) {
  const s = String(name || '').toLowerCase()
  let h = 0
  for (let i = 0; i < s.length; i++) h = (Math.imul(31, h) + s.charCodeAt(i)) | 0
  return `https://kick.com/img/default-profile-pictures/default-avatar-${(Math.abs(h) % 6) + 1}.webp`
}

/** Kick's emote tag in message text: `[emote:<digits>:<name>]` (anything else stays text). */
export const EMOTE_TAG = /\[emote:(\d{1,18}):([A-Za-z0-9_]{1,64})\]/g

export const emoteUrl = (id) => `https://files.kick.com/emotes/${id}/fullsize`

/** The text with each emote tag read as its name. */
export function plainText(text) {
  return String(text || '').replace(EMOTE_TAG, (_, _id, name) => name)
}
