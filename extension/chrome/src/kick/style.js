// A feature's CSS on kick.com: one <style> per call, tagged with the feature's id, gone on removal.

/** Adds `css` to the page; returns its removal. */
export function injectStyle(css, { id = '' } = {}) {
  const s = document.createElement('style')
  s.dataset.kciktv = id
  s.textContent = String(css)
  ;(document.head || document.documentElement).append(s)
  return () => s.remove()
}
