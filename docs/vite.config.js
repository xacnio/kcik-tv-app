import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import ReactMarkdown from 'react-markdown'
import remarkGfm from 'remark-gfm'

const root = fileURLToPath(new URL('.', import.meta.url))
const BASE = '/kcik-tv-app/'
const SITE = `https://xacnio.github.io${BASE}`
const REPO = 'https://github.com/xacnio/kcik-tv-app'

const HOME_TITLE = 'KCIKTV: unofficial Kick client for Android, desktop and Chrome'
const HOME_DESCRIPTION =
  'KCIKTV is a free, open-source and unofficial Kick.com client: an Android app for phones, tablets and Android TV, a native desktop app for Windows, macOS and Linux, and a Chrome extension with end-to-end encrypted messages.'

/** Every page: its address, title, description and, for a document, its Markdown. */
const PAGES = {
  home: { path: '', title: HOME_TITLE, description: HOME_DESCRIPTION },
  privacy: {
    path: 'privacy/',
    title: 'Privacy Policy · KCIKTV',
    description:
      'How the KCIKTV Android app, desktop app and Chrome extension handle your data: no accounts, no servers, anonymous usage counts you can turn off and end-to-end encrypted messages.',
    markdown: 'privacy_policy.md',
  },
  terms: {
    path: 'terms/',
    title: 'Terms of Use · KCIKTV',
    description:
      'The terms for using KCIKTV, the free, open-source and unofficial Kick.com client for Android, desktop and Chrome.',
    markdown: 'terms_of_service.md',
  },
}

/** Inline, so the first frame is already dark (the stylesheet comes later, through the script, in dev) and a
 * document's built-in text looks like the styled page React puts in its place. */
const FIRST_PAINT = `
  <style>
    html { background: #050505; color: #fff; color-scheme: dark; overflow-y: scroll; }
    body { margin: 0; background: #050505; font-family: Inter, system-ui, -apple-system, 'Segoe UI', sans-serif; }
    .prerender { max-width: 48rem; margin: 0 auto; padding: 9rem 1.25rem 6rem; line-height: 1.65; font-size: 15px; color: rgba(255,255,255,.78); }
    .prerender h1 { font-size: 2.25rem; font-weight: 400; color: #fff; margin: 0; }
    .prerender h2 { font-size: 1.25rem; font-weight: 600; color: #fff; margin: 3rem 0 0; }
    .prerender p, .prerender ul, .prerender table { margin: 1rem 0 0; }
    .prerender ul { padding-left: 1.25rem; }
    .prerender li + li { margin-top: .5rem; }
    .prerender strong { color: #fff; font-weight: 600; }
    .prerender a { color: #53FC18; }
    .prerender code { font-size: 13px; }
    .prerender table { border-collapse: collapse; font-size: 14px; }
    .prerender th, .prerender td { text-align: left; vertical-align: top; padding: .5rem .75rem; border-bottom: 1px solid rgba(255,255,255,.08); }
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

/** Fills each page's <head> from PAGES, and builds a document's text into the page for crawlers (React then
 * replaces it with the styled one). */
const pages = () => ({
  name: 'kciktv-pages',
  transformIndexHtml(html) {
    const id = html.match(/<html[^>]*data-page="([a-z]+)"/)?.[1] ?? 'home'
    let out = html.replace('<!--head-->', head(id))
    const file = PAGES[id]?.markdown
    if (file) {
      const markdown = readFileSync(resolve(root, file), 'utf8')
      const body = renderToStaticMarkup(createElement(ReactMarkdown, { remarkPlugins: [remarkGfm] }, markdown))
      out = out.replace('<div id="root"></div>', `<div id="root"><main class="prerender">${body}</main></div>`)
    }
    return out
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
