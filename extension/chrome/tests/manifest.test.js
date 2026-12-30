// The manifest's CSP lets the worker reach exactly the relays the engine uses.
import { expect, test } from 'bun:test'
import { readFileSync } from 'node:fs'
import { DEFAULT_RELAYS } from '../src/engine.js'

const manifest = JSON.parse(readFileSync(new URL('../static/manifest.json', import.meta.url), 'utf8'))

test('connect-src lists every default relay and no wildcard wss', () => {
  const csp = manifest.content_security_policy.extension_pages
  const connect = csp.split(';').map((s) => s.trim()).find((s) => s.startsWith('connect-src')).split(/\s+/).slice(1)
  for (const r of DEFAULT_RELAYS) expect(connect).toContain(r)
  expect(connect).not.toContain('wss:')
})
