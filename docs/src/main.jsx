import React from 'react'
import ReactDOM from 'react-dom/client'
import App from './App.jsx'
import privacy from '../privacy_policy.md?raw'
import terms from '../terms_of_service.md?raw'
import './index.css'

// Each page is its own HTML file (index, privacy/, terms/) that names itself on <html data-page>.
const page = document.documentElement.dataset.page || 'home'

// The old in-page addresses (#/privacy) that the apps and store listings still link to.
const legacy = window.location.hash.match(/^#\/(privacy|terms)/)
if (page === 'home' && legacy) {
  window.location.replace(`${import.meta.env.BASE_URL}${legacy[1]}/`)
} else {
  const markdown = { privacy, terms }[page]
  ReactDOM.createRoot(document.getElementById('root')).render(
    <React.StrictMode>
      <App page={page} markdown={markdown} />
    </React.StrictMode>,
  )
}
