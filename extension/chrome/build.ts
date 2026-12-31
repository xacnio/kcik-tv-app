// Bundles the worker (ES module), the kick.com scripts and the extension pages' scripts (classic
// scripts) into dist/, with the manifest, the pages and icons: load dist/ as an unpacked extension.
// The features are bundled into the entry that runs them (see src/features/index.js).
//
// What ships has no comments and is minified, the CSS in the scripts' template strings too. Each script
// starts with the copyright line; the bundled libraries' notices go to LICENSES.txt.
//
//   bun run build.ts         dist/
//   bun run build.ts --zip   dist/ and ../../artifacts/KCIKTV_<version>_chrome.zip (the store upload)
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { join, relative } from 'node:path'
import { deflateRawSync } from 'node:zlib'

const ENTRIES = [
  ['src/background.js', 'esm'], // service worker
  ['src/content.js', 'iife'], // kick.com, isolated world: the feature runner
  ['src/main.js', 'iife'], // kick.com, page world
  ['src/ui.js', 'iife'], // the frames on kick.com (messenger panel, chat windows, settings hub)
  ['src/popup.js', 'iife'], // toolbar popup (the settings view)
] as const

const pkg = JSON.parse(readFileSync('package.json', 'utf8'))
const version: string = JSON.parse(readFileSync('static/manifest.json', 'utf8')).version
if (version !== pkg.version) throw new Error(`manifest.json is ${version}, package.json is ${pkg.version}`)
const holder = readFileSync('../../LICENSE', 'utf8').match(/^Copyright \(c\) (.+)$/m)?.[1].trim()
if (!holder) throw new Error('No copyright line in LICENSE')
const BANNER = `/*! KCIKTV ${version} | Copyright (c) ${holder} | MIT License | https://kcik-tv.xacnio.dev */\n`

/** CSS without comments and with no more whitespace than it needs. `+` and `-` keep theirs (calc()). */
const minifyCss = (css: string) =>
  css
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/\s+/g, ' ')
    .replace(/\s*([{};,>])\s*/g, '$1')
    .replace(/:\s+/g, ':')
    .replace(/;}/g, '}')

/** The style sheets: `const CSS = \`…\`` and `function NAV_CSS() { return \`…\` }` (any name ending in CSS). */
const CSS_TEMPLATE = /(\b[A-Z_]*CSS(?:\s*=|\(\)\s*\{\s*return)\s*)`([^`]*)`/g

const cssInJs: import('bun').BunPlugin = {
  name: 'css-in-js',
  setup(build) {
    build.onLoad({ filter: /[\\/]src[\\/].*\.js$/ }, ({ path }) => {
      const source = readFileSync(path, 'utf8')
      const contents = source.replace(CSS_TEMPLATE, (_, head: string, body: string) => {
        // Only the text between the ${…} parts is CSS.
        const parts = body.split(/(\$\{[^}]*\})/)
        return head + '`' + parts.map((p, i) => (i % 2 ? p : minifyCss(p))).join('').trim() + '`'
      })
      return { contents, loader: 'js' }
    })
  },
}

/** The libraries' notices (/*! … *\/) come out of the scripts; LICENSES.txt carries their licenses. */
const LEGAL = /\/\*![\s\S]*?\*\/\n?/g

rmSync('dist', { recursive: true, force: true })
mkdirSync('dist', { recursive: true })
for (const [entry, format] of ENTRIES) {
  const r = await Bun.build({ entrypoints: [entry], outdir: 'dist', format, target: 'browser', minify: true, plugins: [cssInJs] })
  if (!r.success) {
    for (const l of r.logs) console.error(l)
    process.exit(1)
  }
  for (const out of r.outputs) {
    const code = readFileSync(out.path, 'utf8').replace(LEGAL, '').trim()
    writeFileSync(out.path, BANNER + code + '\n')
  }
}
cpSync('static', 'dist', { recursive: true })

// The pages: no line breaks or indentation.
for (const page of ['popup.html', 'ui.html']) {
  const html = readFileSync(join('dist', page), 'utf8')
  writeFileSync(join('dist', page), html.replace(/<!--[\s\S]*?-->/g, '').replace(/>\s+</g, '><').trim())
}
// The manifest on one line.
writeFileSync('dist/manifest.json', JSON.stringify(JSON.parse(readFileSync('dist/manifest.json', 'utf8'))))

// Every library the bundles can take code from: the dependencies, and theirs.
const libraries = new Map<string, string>()
const walk = (name: string) => {
  const dir = join('node_modules', name)
  if (libraries.has(name) || !existsSync(dir)) return
  const meta = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'))
  const file = readdirSync(dir).find((f) => /^licen[cs]e/i.test(f))
  libraries.set(name, `${name} ${meta.version} (${meta.license})\n\n${file ? readFileSync(join(dir, file), 'utf8').trim() : meta.license}`)
  for (const dep of Object.keys(meta.dependencies ?? {})) walk(dep)
}
for (const dep of Object.keys(pkg.dependencies ?? {})) walk(dep)
const rule = '\n\n' + '-'.repeat(72) + '\n\n'
writeFileSync(
  'dist/LICENSES.txt',
  `KCIKTV ${version}\n\n${readFileSync('../../LICENSE', 'utf8').trim()}${rule}Libraries bundled into the scripts${rule}` +
    [...libraries.keys()].sort().map((k) => libraries.get(k)).join(rule) +
    '\n',
)

// Nothing that reads like a comment is left in the scripts (but the copyright line).
for (const f of readdirSync('dist').filter((f) => f.endsWith('.js'))) {
  const code = readFileSync(join('dist', f), 'utf8').slice(BANNER.length)
  const left = code.match(/\/\*[\s!*][\s\S]{0,40}/)
  if (left) {
    console.error(`${f} still has a comment: ${left[0]}`)
    process.exit(1)
  }
}
console.log('dist/ ready')

if (process.argv.includes('--zip')) {
  const files: string[] = []
  const list = (dir: string) => {
    for (const f of readdirSync(dir).sort()) {
      const p = join(dir, f)
      if (statSync(p).isDirectory()) list(p)
      else files.push(p)
    }
  }
  list('dist')
  if (!existsSync('../../artifacts')) mkdirSync('../../artifacts')
  const zip = `../../artifacts/KCIKTV_${version}_chrome.zip`
  writeFileSync(zip, makeZip(files.map((p) => [relative('dist', p).replaceAll('\\', '/'), readFileSync(p)])))
  console.log(`${zip} (${files.length} files)`)
}

/** A zip of the files, deflated, with a fixed date so the same build makes the same zip. */
function makeZip(entries: [string, Buffer][]): Buffer {
  const local: Buffer[] = []
  const central: Buffer[] = []
  let offset = 0
  const time = 0 // 00:00:00
  const date = ((2026 - 1980) << 9) | (1 << 5) | 1 // 2026-01-01
  for (const [name, data] of entries) {
    const packed = deflateRawSync(data, { level: 9 })
    const crc = Bun.hash.crc32(data)
    const n = Buffer.from(name, 'utf8')
    const head = Buffer.alloc(30)
    head.writeUInt32LE(0x04034b50, 0)
    head.writeUInt16LE(20, 4)
    head.writeUInt16LE(0x0800, 6) // UTF-8 names
    head.writeUInt16LE(8, 8) // deflate
    head.writeUInt16LE(time, 10)
    head.writeUInt16LE(date, 12)
    head.writeUInt32LE(crc, 14)
    head.writeUInt32LE(packed.length, 18)
    head.writeUInt32LE(data.length, 22)
    head.writeUInt16LE(n.length, 26)
    local.push(head, n, packed)
    const dir = Buffer.alloc(46)
    dir.writeUInt32LE(0x02014b50, 0)
    dir.writeUInt16LE(20, 4)
    dir.writeUInt16LE(20, 6)
    dir.writeUInt16LE(0x0800, 8)
    dir.writeUInt16LE(8, 10)
    dir.writeUInt16LE(time, 12)
    dir.writeUInt16LE(date, 14)
    dir.writeUInt32LE(crc, 16)
    dir.writeUInt32LE(packed.length, 20)
    dir.writeUInt32LE(data.length, 24)
    dir.writeUInt16LE(n.length, 28)
    dir.writeUInt32LE(offset, 42)
    central.push(dir, n)
    offset += head.length + n.length + packed.length
  }
  const size = central.reduce((s, b) => s + b.length, 0)
  const end = Buffer.alloc(22)
  end.writeUInt32LE(0x06054b50, 0)
  end.writeUInt16LE(entries.length, 8)
  end.writeUInt16LE(entries.length, 10)
  end.writeUInt32LE(size, 12)
  end.writeUInt32LE(offset, 16)
  return Buffer.concat([...local, ...central, end])
}
