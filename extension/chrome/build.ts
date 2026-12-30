// Bundles the worker (ES module), the kick.com scripts and the extension pages' scripts (classic
// scripts) into dist/, with the manifest, the pages and icons: load dist/ as an unpacked extension.
// The features are bundled into the entry that runs them (see src/features/index.js).
import { cpSync, mkdirSync, rmSync } from 'node:fs'

const ENTRIES = [
  ['src/background.js', 'esm'], // service worker
  ['src/content.js', 'iife'], // kick.com, isolated world: the feature runner
  ['src/main.js', 'iife'], // kick.com, page world
  ['src/ui.js', 'iife'], // the frames on kick.com (messenger panel, chat windows, hub)
  ['src/popup.js', 'iife'], // toolbar popup
  ['src/options.js', 'iife'], // options page
] as const

rmSync('dist', { recursive: true, force: true })
mkdirSync('dist', { recursive: true })
for (const [entry, format] of ENTRIES) {
  const r = await Bun.build({ entrypoints: [entry], outdir: 'dist', format, target: 'browser', minify: true })
  if (!r.success) {
    for (const l of r.logs) console.error(l)
    process.exit(1)
  }
}
cpSync('static', 'dist', { recursive: true })
console.log('dist/ ready')
