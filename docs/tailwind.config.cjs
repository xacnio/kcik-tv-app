/** @type {import('tailwindcss').Config} */
module.exports = {
  content: ['./index.html', './src/**/*.{js,ts,jsx,tsx}'],
  theme: {
    extend: {
      colors: {
        // The green lives only in --brand (src/index.css); never write it here.
        brand: 'var(--brand)',
        'brand-ink': 'var(--brand-ink)',
        page: '#050505',
        muted: '#8C9099',
        soft: 'rgba(255,255,255,.78)',
        surface: 'rgba(255,255,255,.045)',
        'surface-hi': 'rgba(255,255,255,.075)',
        line: 'rgba(255,255,255,.07)',
        'line-hi': 'rgba(255,255,255,.12)',
      },
      fontFamily: {
        sans: ['Inter', 'ui-sans-serif', 'system-ui', '-apple-system', '"Segoe UI"', 'Roboto', 'sans-serif'],
        display: ['"Black Ops One"', 'Inter', 'ui-sans-serif', 'system-ui', 'sans-serif'],
        mono: ['ui-monospace', 'SFMono-Regular', 'Menlo', 'Consolas', 'monospace'],
      },
    },
  },
  plugins: [],
}
