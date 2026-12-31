import React from 'react'
import { renderToString } from 'react-dom/server'
import App from './App.jsx'
import privacy from '../privacy_policy.md?raw'
import terms from '../terms_of_service.md?raw'

/** A page as HTML, built into dist by prerender.js; the browser then only hydrates it. */
export const render = (page) => renderToString(<App page={page} markdown={{ privacy, terms }[page]} />)
