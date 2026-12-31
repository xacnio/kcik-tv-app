// After `vite build` and the SSR build: puts each page's rendered HTML into its dist file, so it arrives whole
// (styled, final size) instead of being drawn by the script after load.
import { readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { render } from './dist-ssr/entry-server.js'

const dist = (path) => fileURLToPath(new URL(`./dist/${path}`, import.meta.url))
const PAGES = { home: 'index.html', privacy: 'privacy/index.html', terms: 'terms/index.html' }

for (const [page, file] of Object.entries(PAGES)) {
  const html = readFileSync(dist(file), 'utf8')
  if (!html.includes('<div id="root"></div>')) throw new Error(`${file}: no empty root to fill`)
  writeFileSync(dist(file), html.replace('<div id="root"></div>', `<div id="root">${render(page)}</div>`))
  console.log(`prerendered ${file}`)
}
