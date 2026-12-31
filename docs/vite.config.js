import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'

const root = fileURLToPath(new URL('.', import.meta.url))
const BASE = '/kcik-tv-app/'
const SITE = `https://xacnio.github.io${BASE}`
const REPO = 'https://github.com/xacnio/kcik-tv-app'

const HOME_TITLE = 'KCIKTV: unofficial Kick client for Android, desktop and Chrome'
const HOME_DESCRIPTION =
  'KCIKTV is a free, open-source and unofficial Kick.com client: an Android app for phones, tablets and Android TV, a native desktop app for Windows, macOS and Linux, and a Chrome extension with end-to-end encrypted messages.'

/** Every page: its address, title and description. */
const PAGES = {
  home: { path: '', title: HOME_TITLE, description: HOME_DESCRIPTION },
  privacy: {
    path: 'privacy/',
    title: 'Privacy Policy · KCIKTV',
    description:
      'How the KCIKTV Android app, desktop app and Chrome extension handle your data: no accounts, no servers, anonymous usage counts you can turn off and end-to-end encrypted messages.',
  },
  terms: {
    path: 'terms/',
    title: 'Terms of Use · KCIKTV',
    description:
      'The terms for using KCIKTV, the free, open-source and unofficial Kick.com client for Android, desktop and Chrome.',
  },
}

/** Inline, so the very first frame is already dark. */
const FIRST_PAINT = `
  <style>
    html { background: #050505; color: #fff; color-scheme: dark; overflow-y: scroll; }
    body { margin: 0; background: #050505; font-family: Inter, system-ui, -apple-system, 'Segoe UI', sans-serif; }
  </style>`

const escape = (s) => s.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;').replace(/>/g, '&gt;')

/** What search engines read about the apps on the home page. */
const softwareJsonLd = () =>
  JSON.stringify({
    '@context': 'https://schema.org',
    '@type': 'SoftwareApplication',
    name: 'KCIKTV',
    url: SITE,
    description: HOME_DESCRIPTION,
    applicationCategory: 'MultimediaApplication',
    operatingSystem: 'Android, Android TV, Windows, macOS, Linux, Chrome',
    image: `${SITE}og.png`,
    license: `${REPO}/blob/master/LICENSE`,
    codeRepository: REPO,
    downloadUrl: `${REPO}/releases`,
    isAccessibleForFree: true,
    offers: { '@type': 'Offer', price: '0', priceCurrency: 'USD' },
    author: { '@type': 'Person', name: 'xacnio', url: 'https://github.com/xacnio' },
  })

const head = (id) => {
  const page = PAGES[id]
  const url = SITE + page.path
  const title = escape(page.title)
  const description = escape(page.description)
  const image = `${SITE}og.png`
  return `${FIRST_PAINT}
  <title>${title}</title>
  <meta name="description" content="${description}" />
  <link rel="canonical" href="${url}" />
  <meta name="robots" content="index, follow" />

  <meta property="og:type" content="website" />
  <meta property="og:site_name" content="KCIKTV" />
  <meta property="og:url" content="${url}" />
  <meta property="og:title" content="${title}" />
  <meta property="og:description" content="${description}" />
  <meta property="og:image" content="${image}" />
  <meta property="og:image:width" content="1200" />
  <meta property="og:image:height" content="630" />
  <meta property="og:image:alt" content="The KCIKTV desktop app's home page next to the KCIKTV logo" />
  <meta name="twitter:card" content="summary_large_image" />
  <meta name="twitter:title" content="${title}" />
  <meta name="twitter:description" content="${description}" />
  <meta name="twitter:image" content="${image}" />${
    id === 'home' ? `\n  <script type="application/ld+json">${softwareJsonLd()}</script>` : ''
  }`
}

/** Fills each page's <head> from PAGES (prerender.js puts the rendered page into its body). */
const pages = () => ({
  name: 'kciktv-pages',
  transformIndexHtml(html) {
    const id = html.match(/<html[^>]*data-page="([a-z]+)"/)?.[1] ?? 'home'
    return html.replace('<!--head-->', head(id))
  },
})

// https://vitejs.dev/config/
export default defineConfig({
  base: BASE,
  plugins: [react(), pages()],
  build: {
    rollupOptions: {
      input: {
        main: resolve(root, 'index.html'),
        privacy: resolve(root, 'privacy/index.html'),
        terms: resolve(root, 'terms/index.html'),
      },
    },
  },
})
