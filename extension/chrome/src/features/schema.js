// The settings controls a feature may declare, and how a stored value is read back against one.
//
//   { type: 'toggle', key, label, desc?, default: boolean }
//   { type: 'select', key, label, desc?, default, options: [{ value: string, label }] }
//   { type: 'number', key, label, desc?, default, min, max, step?, unit?, slider? }
//   { type: 'text',   key, label, desc?, default, maxLength, placeholder? }
//   { type: 'color',  key, label, desc?, default: '#rrggbb' }
//
// `label`, `desc`, option labels and `placeholder` are string keys (src/strings.js). `store: 'bridge'`
// marks a value the feature's worker side keeps itself (read and written through the worker).

export const CONTROL_TYPES = ['toggle', 'select', 'number', 'text', 'color']

const COLOR = /^#[0-9a-f]{6}$/i
// Control characters (newlines included) never belong in a one-line setting.
const CONTROL_CHARS = /[\u0000-\u001f\u007f]/g

/** `value` as `control` takes it: the default when it doesn't fit, else clamped into its range. */
export function clampValue(control, value) {
  const d = control.default
  switch (control.type) {
    case 'toggle':
      return typeof value === 'boolean' ? value : d
    case 'select':
      return control.options.some((o) => o.value === value) ? value : d
    case 'number': {
      const n = typeof value === 'number' ? value : typeof value === 'string' && value.trim() !== '' ? Number(value) : NaN
      if (!Number.isFinite(n)) return d
      let v = Math.min(control.max, Math.max(control.min, n))
      if (control.step > 0) {
        v = control.min + Math.round((v - control.min) / control.step) * control.step
        // Rounded to the step's decimals, so 0.1 steps don't drift into 0.30000000000000004.
        const decimals = (String(control.step).split('.')[1] || '').length
        v = Number(Math.min(control.max, v).toFixed(decimals))
      }
      return v
    }
    case 'text':
      return typeof value === 'string' ? value.replace(CONTROL_CHARS, '').slice(0, control.maxLength) : d
    case 'color':
      return typeof value === 'string' && COLOR.test(value) ? value.toLowerCase() : d
    default:
      return d
  }
}

/** The controls whose values live in the extension's settings (not the bridged ones). */
export const localControls = (def) => (def.settings || []).filter((c) => c.store !== 'bridge')
export const bridgedControls = (def) => (def.settings || []).filter((c) => c.store === 'bridge')

/** A feature's settings at their defaults. */
export function defaultValues(def) {
  const out = {}
  for (const c of localControls(def)) out[c.key] = c.default
  return out
}
