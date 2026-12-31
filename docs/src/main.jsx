import React from 'react'
import ReactDOM from 'react-dom/client'
import App from './App.jsx'
import privacy from '../privacy_policy.md?raw'
import terms from '../terms_of_service.md?raw'

// Each page is its own HTML file (index, privacy/, terms/) that names itself on <html data-page>.
const page = document.documentElement.dataset.page || 'home'

// The old in-page addresses (#/privacy) that the apps and store listings still link to.
const legacy = window.location.hash.match(/^#\/(privacy|terms)/)
if (page === 'home' && legacy) {
  window.location.replace(`${import.meta.env.BASE_URL}${legacy[1]}/`)
} else {
  const markdown = { privacy, terms }[page]
  const root = document.getElementById('root')
  const app = (
    <React.StrictMode>
      <App page={page} markdown={markdown} />
    </React.StrictMode>
  )
  // Built pages arrive rendered (prerender.js) and are only hydrated; the dev server sends an empty root.
  if (root.hasChildNodes()) ReactDOM.hydrateRoot(root, app)
  else ReactDOM.createRoot(root).render(app)
}
