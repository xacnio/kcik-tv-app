// Unicode emoji by group: the list the phone and desktop apps use too (data/emoji/emoji.txt, built
// into the script): "@key" starts a group, every other line is "<emoji> <english name>".
import RAW from '../../../data/emoji/emoji.txt'

/** [{ key, items: [{ e, name }] }] in the file's order. */
export const GROUPS = (() => {
  const out = []
  let g = null
  for (const line of RAW.split('\n')) {
    if (!line || line.startsWith('#')) continue
    if (line.startsWith('@')) {
      g = { key: line.slice(1).trim(), items: [] }
      out.push(g)
      continue
    }
    const sp = line.indexOf(' ')
    if (g && sp > 0) g.items.push({ e: line.slice(0, sp), name: line.slice(sp + 1).trim() })
  }
  return out
})()

/** Emoji whose English name has every word of the query, the first `max`. */
export function search(query, max = 240) {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean)
  if (!words.length) return []
  const out = []
  for (const g of GROUPS) {
    for (const it of g.items) {
      if (words.every((w) => it.name.includes(w))) {
        out.push(it.e)
        if (out.length >= max) return out
      }
    }
  }
  return out
}
