import { cssVariables, isColour, luminance } from './colours'
import { defaultStorage } from './storage'
import { CUSTOM, DEFAULT_THEME, SHIPPED, SHIPPED_NAMES, TOKEN_GROUPS } from './themes'

const SCHEME_TOKEN = 'surface'
const LIGHT_FROM_LUMINANCE = 0.4
const KEPT = 'drover.theme'
const SWATCH = [
  ['ui', 'surface'],
  ['terminal', 'background'],
  ['ui', 'text'],
  ['ui', 'accent'],
  ['ui', 'warning']
]

export function shippedAppearance(name) {
  const known = SHIPPED_NAMES.includes(name) ? name : DEFAULT_THEME
  const { scheme, minimumContrast, ui, terminal } = SHIPPED[known]
  return { name: known, base: known, scheme, minimumContrast, ui: { ...ui }, terminal: { ...terminal }, ignored: [] }
}

function customized(custom) {
  const written = custom && typeof custom === 'object' ? custom : {}
  const ignored = SHIPPED_NAMES.includes(written.base) ? [] : ['base']
  const base = shippedAppearance(written.base)
  const picked = (group) =>
    Object.fromEntries(
      TOKEN_GROUPS[group].map((token) => {
        const value = written[group]?.[token]
        if (isColour(token, value)) {
          return [token, value.toLowerCase()]
        }
        ignored.push(`${group}.${token}`)
        return [token, base[group][token]]
      })
    )
  const ui = picked('ui')
  const terminal = picked('terminal')
  const scheme = luminance(ui[SCHEME_TOKEN]) > LIGHT_FROM_LUMINANCE ? 'light' : 'dark'
  return { name: CUSTOM, base: base.name, scheme, minimumContrast: base.minimumContrast, ui, terminal, ignored }
}

export function appearanceOf({ theme, customTheme } = {}) {
  return theme === CUSTOM ? customized(customTheme) : shippedAppearance(theme)
}

export function customOf(appearance) {
  return { base: appearance.base, ui: { ...appearance.ui }, terminal: { ...appearance.terminal } }
}

export function isCustomEdited(custom) {
  const shipped = shippedAppearance(custom.base)
  return Object.keys(TOKEN_GROUPS).some((group) => TOKEN_GROUPS[group].some((token) => custom[group][token] !== shipped[group][token]))
}

export function customProblem(custom) {
  if (!SHIPPED_NAMES.includes(custom?.base)) {
    return 'base'
  }
  for (const [group, tokens] of Object.entries(TOKEN_GROUPS)) {
    const written = custom[group] && typeof custom[group] === 'object' ? custom[group] : {}
    const unknown = Object.keys(written).find((token) => !tokens.includes(token))
    const wrong = unknown || tokens.find((token) => !isColour(token, written[token]))
    if (wrong) {
      return `${group}.${wrong}`
    }
  }
  return ''
}

export function swatchOf(appearance) {
  return SWATCH.map(([group, token]) => appearance[group][token])
}

export function terminalTheme(appearance) {
  return {
    ...appearance.terminal,
    scrollbarSliderBackground: appearance.ui.scroll,
    scrollbarSliderHoverBackground: appearance.ui.scrollHover,
    scrollbarSliderActiveBackground: appearance.ui.scrollHover
  }
}

export function applyAppearance(appearance, root = globalThis.document?.documentElement, storage = undefined) {
  const variables = cssVariables(appearance)
  for (const [name, value] of Object.entries(variables)) {
    root.style.setProperty(name, value)
  }
  root.style.colorScheme = appearance.scheme
  try {
    ;(storage ?? defaultStorage()).setItem(KEPT, JSON.stringify({ scheme: appearance.scheme, variables }))
  } catch (err) {
    console.error(err)
  }
}

export { cssVariables, isColour, luminance }
