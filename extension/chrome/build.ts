// Bundles the worker (ES module), the kick.com scripts and the panel page's script (classic
// scripts) into dist/, with the manifest, the page and icons: load dist/ as an unpacked extension.
import { cpSync, mkdirSync, rmSync } from 'node:fs'

rmSync('dist', { recursive: true, force: true })
mkdirSync('dist', { recursive: true })
for (const [entry, format] of [['src/background.js', 'esm'], ['src/content.js', 'iife'], ['src/main.js', 'iife'], ['src/ui.js', 'iife']] as const) {
  const r = await Bun.build({ entrypoints: [entry], outdir: 'dist', format, target: 'browser', minify: true })
  if (!r.success) {
    for (const l of r.logs) console.error(l)
    process.exit(1)
  }
}
cpSync('static', 'dist', { recursive: true })
console.log('dist/ ready')
