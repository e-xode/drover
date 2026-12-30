import { readFileSync } from 'node:fs'
import { runInNewContext } from 'node:vm'
import { describe, expect, it } from 'vitest'
import { createMockBackend } from '../../src/backend/mock'
import { terminalOptions } from '../../src/panes/terminalOptions'
import { DEFAULT_SETTINGS } from '../../src/shared/settings'
import {
  appearanceOf,
  applyAppearance,
  cssVariables,
  customOf,
  customProblem,
  isColour,
  isCustomEdited,
  luminance,
  shippedAppearance,
  swatchOf,
  terminalTheme
} from '../../src/shared/theme'
import { ANSI_TOKENS, SCREEN_TOKENS, SHIPPED, SHIPPED_NAMES, TERMINAL_TOKENS, THEME_NAMES, UI_TOKENS } from '../../src/shared/themes'
import { createFleetActions } from '../../src/stores/fleet'
import en from '../../src/i18n/en.json'

const BOOT = readFileSync(new URL('../../public/theme-boot.js', import.meta.url), 'utf8')
const CORE = readFileSync(new URL('../../crates/drover-core/src/theme.rs', import.meta.url), 'utf8')
const STYLES = readFileSync(new URL('../../src/styles/variables.scss', import.meta.url), 'utf8')
const XTERM_DEFAULT_ANSI = [
  '#2e3436', '#cc0000', '#4e9a06', '#c4a000', '#3465a4', '#75507b', '#06989a', '#d3d7cf',
  '#555753', '#ef2929', '#8ae234', '#fce94f', '#729fcf', '#ad7fa8', '#34e2e2', '#eeeeec'
]
const NIGHT_LIFTED = { red: '#e26159', blue: '#5a8fe8', magenta: '#a878c8', brightBlack: '#747c8d', brightRed: '#f0776e' }
const READABLE_TEXT = 4.5
const READABLE_MARK = 3
const INTERFACE_PAIRS = [
  ['text', 'surface', READABLE_TEXT],
  ['text', 'surfaceRaised', READABLE_TEXT],
  ['textMuted', 'surface', READABLE_TEXT],
  ['textMuted', 'surfaceRaised', READABLE_TEXT],
  ['accentContrast', 'accent', READABLE_TEXT],
  ['accent', 'surface', READABLE_MARK],
  ['warning', 'surface', READABLE_MARK],
  ['warning', 'surfaceRaised', READABLE_MARK],
  ['danger', 'surface', READABLE_TEXT],
  ['danger', 'surfaceRaised', READABLE_MARK],
  ['text', 'surface', READABLE_MARK],
  ['textMuted', 'surface', READABLE_MARK]
]

function contrast(one, other) {
  const [dark, light] = [luminance(one), luminance(other)].sort((a, b) => a - b)
  return (light + 0.05) / (dark + 0.05)
}

function memory(initial = {}) {
  const kept = new Map(Object.entries(initial))
  return { getItem: (key) => kept.get(key) ?? null, setItem: (key, value) => kept.set(key, value) }
}

function fakeRoot() {
  const set = {}
  return { set, style: { setProperty: (name, value) => (set[name] = value) } }
}

function listedInCore(name) {
  const body = CORE.match(new RegExp(`pub const ${name}: \\[&str; \\d+\\] = \\[([^\\]]+)\\]`))[1]
  return [...body.matchAll(/"([A-Za-z]+)"/g)].map((match) => match[1])
}

describe('the themes shipped with Drover', () => {
  it('hold the same colours in the same order, each a hexadecimal value', () => {
    for (const [name, theme] of Object.entries(SHIPPED)) {
      expect(Object.keys(theme), name).toEqual(['scheme', 'minimumContrast', 'ui', 'terminal'])
      expect(Object.keys(theme.ui), name).toEqual(UI_TOKENS)
      expect(Object.keys(theme.terminal), name).toEqual(TERMINAL_TOKENS)
      expect(['dark', 'light'], name).toContain(theme.scheme)
      expect(luminance(theme.ui.surface) > 0.4, name).toBe(theme.scheme === 'light')
      for (const group of ['ui', 'terminal']) {
        const wrong = Object.entries(theme[group]).filter(([token, value]) => !isColour(token, value) || value !== value.toLowerCase())
        expect(wrong, name).toEqual([])
      }
    }
    expect(UI_TOKENS).toHaveLength(15)
    expect([...SCREEN_TOKENS, ...ANSI_TOKENS]).toEqual(TERMINAL_TOKENS)
    expect(ANSI_TOKENS).toHaveLength(16)
  })

  it('are the ones the core knows, colour for colour', () => {
    expect(listedInCore('UI_TOKENS')).toEqual(UI_TOKENS)
    expect(listedInCore('TERMINAL_TOKENS')).toEqual(TERMINAL_TOKENS)
    for (const name of THEME_NAMES) {
      expect(CORE, name).toContain(`=> "${name}"`)
    }
  })

  it('have a name and every colour a label', () => {
    expect(THEME_NAMES.filter((name) => !en.settings.theme.names[name])).toEqual([])
    expect([...UI_TOKENS, ...TERMINAL_TOKENS].filter((token) => !en.settings.theme.tokens[token])).toEqual([])
    expect(Object.keys(en.settings.theme.tokens)).toHaveLength(UI_TOKENS.length + TERMINAL_TOKENS.length)
  })

  it('keep Night as Drover looked before themes, the colours hard to read lifted', () => {
    const night = shippedAppearance('night')
    expect(night.ui).toEqual({
      bg: '#0e1014', surface: '#15181e', surfaceRaised: '#1c2028', border: '#272c37', borderStrong: '#454d5e',
      text: '#e7e9ee', textMuted: '#8d95a8', accent: '#6ea8fe', accentContrast: '#0b1220', success: '#4fd08a',
      warning: '#f2b84b', danger: '#f0736a', scroll: '#5d667a', scrollHover: '#8d95a8', overlay: '#04060aa8'
    })
    expect(Math.round(0.66 * 255).toString(16)).toBe(night.ui.overlay.slice(7))
    expect(terminalTheme(night)).toMatchObject({
      background: '#0b0d11', foreground: '#e7e9ee', cursor: '#6ea8fe', cursorAccent: '#000000', selectionBackground: '#2b3b57',
      scrollbarSliderBackground: '#5d667a', scrollbarSliderHoverBackground: '#8d95a8', scrollbarSliderActiveBackground: '#8d95a8'
    })
    expect(ANSI_TOKENS.map((token) => night.terminal[token])).toEqual(
      ANSI_TOKENS.map((token, place) => NIGHT_LIFTED[token] ?? XTERM_DEFAULT_ANSI[place])
    )
    expect(Object.keys(NIGHT_LIFTED).filter((token) => contrast(night.terminal[token], night.terminal.background) < READABLE_TEXT)).toEqual([])
    expect(terminalOptions(DEFAULT_SETTINGS.terminal, night).minimumContrastRatio).toBe(1)
  })

  it('can be read: every pair of the interface passes its WCAG threshold', () => {
    for (const name of SHIPPED_NAMES) {
      const { ui } = shippedAppearance(name)
      const low = INTERFACE_PAIRS.filter(([front, back, needed]) => contrast(ui[front], ui[back]) < needed)
      expect(low, name).toEqual([])
    }
  })

  it('ask the terminal for a readable contrast wherever a colour of the palette is not, Night left as it was', () => {
    for (const name of SHIPPED_NAMES.filter((shipped) => shipped !== 'night')) {
      const { terminal, minimumContrast } = shippedAppearance(name)
      expect(contrast(terminal.cursor, terminal.background), name).toBeGreaterThanOrEqual(READABLE_MARK)
      const low = ['foreground', ...ANSI_TOKENS].filter((token) => contrast(terminal[token], terminal.background) < READABLE_TEXT)
      expect(low.length === 0 || minimumContrast >= READABLE_TEXT, name).toBe(true)
      expect(terminalOptions(DEFAULT_SETTINGS.terminal, shippedAppearance(name)).minimumContrastRatio).toBe(minimumContrast)
    }
    expect(contrast(SHIPPED.night.terminal.foreground, SHIPPED.night.terminal.background)).toBeGreaterThanOrEqual(READABLE_TEXT)
  })
})

describe('a colour', () => {
  it('is six hexadecimal digits, eight for the veil only', () => {
    expect(isColour('bg', '#A1b2C3')).toBe(true)
    expect(isColour('overlay', '#a1b2c3d4')).toBe(true)
    for (const value of ['', '#', 'a1b2c3', '#a1b2c', '#a1b2c3d', '#a1b2c3d4', '#a1b2cg', '#a1b2c3 ', 'red', 'var(--x)', 7, null, undefined]) {
      expect(isColour('bg', value), String(value)).toBe(false)
    }
  })
})

describe('the theme shown', () => {
  it('is Night when the name is unknown', () => {
    for (const theme of [undefined, null, 'sepia', 12, 'Day']) {
      expect(appearanceOf({ theme })).toEqual(shippedAppearance('night'))
    }
    expect(appearanceOf({ theme: 'paper' }).scheme).toBe('light')
  })

  it('takes a custom value from its base when it is missing or badly written, and says which', () => {
    const day = shippedAppearance('day')
    const shown = appearanceOf({
      theme: 'custom',
      customTheme: {
        base: 'day',
        ui: { bg: '#ABCDEF', surface: 'red', text: '#12345', accent: 7, border: '#11223344', overlay: '#11223344', unknown: '#000000' },
        terminal: { red: '#010203', green: ' #010203' }
      }
    })
    expect(shown).toMatchObject({ name: 'custom', base: 'day', scheme: 'light', minimumContrast: day.minimumContrast })
    expect(shown.ui).toMatchObject({ bg: '#abcdef', overlay: '#11223344', surface: day.ui.surface, text: day.ui.text, accent: day.ui.accent, border: day.ui.border })
    expect(shown.terminal).toMatchObject({ red: '#010203', green: day.terminal.green })
    expect(Object.keys(shown.ui)).toEqual(UI_TOKENS)
    expect(shown.ignored).toEqual(expect.arrayContaining(['ui.surface', 'ui.text', 'ui.accent', 'ui.border', 'terminal.green']))
    expect(shown.ignored.filter((token) => ['ui.bg', 'ui.overlay', 'terminal.red', 'ui.unknown'].includes(token))).toEqual([])
  })

  it('is Night, every value listed, when the custom theme cannot be read at all', () => {
    for (const customTheme of [undefined, null, 4, {}, { base: 'custom', ui: [], terminal: 'x' }, { base: 'sepia' }]) {
      const shown = appearanceOf({ theme: 'custom', customTheme })
      expect(shown).toMatchObject({ name: 'custom', base: 'night', scheme: 'dark', ui: SHIPPED.night.ui, terminal: SHIPPED.night.terminal })
      expect(shown.ignored).toHaveLength(37)
      expect(shown.ignored[0]).toBe('base')
    }
  })

  it('is light or dark by its own surface when it is custom', () => {
    const custom = customOf(shippedAppearance('day'))
    expect(appearanceOf({ theme: 'custom', customTheme: { ...custom, ui: { ...custom.ui, surface: '#101216' } } }).scheme).toBe('dark')
    expect(appearanceOf({ theme: 'custom', customTheme: custom }).scheme).toBe('light')
  })

  it('reaches the styles as one custom property for each colour variable, and nothing that is not a colour', () => {
    const variables = cssVariables(shippedAppearance('day'))
    const used = [...STYLES.matchAll(/^\$color-[a-z-]+: var\((--color-[a-z-]+)\);$/gm)].map((match) => match[1])
    expect(Object.keys(variables).sort()).toEqual(used.sort())
    expect(STYLES).not.toMatch(/#[0-9a-fA-F]{3,8}\b|rgba?\(/)
    expect(variables['--color-surface-raised']).toBe('#fafbfc')
    expect(variables['--color-terminal-bg']).toBe('#f4f5f7')
    expect(variables['--color-overlay']).toBe('#0d101566')
    const tampered = shippedAppearance('day')
    tampered.ui.bg = 'red; background: url(x)'
    expect(cssVariables(tampered)['--color-bg']).toBeUndefined()
  })

  it('gives the terminal its colours, the scroll mark of the interface and the contrast of the theme', () => {
    const day = shippedAppearance('day')
    const options = terminalOptions(DEFAULT_SETTINGS.terminal, day)
    expect(options.theme).toEqual({
      ...day.terminal,
      scrollbarSliderBackground: day.ui.scroll,
      scrollbarSliderHoverBackground: day.ui.scrollHover,
      scrollbarSliderActiveBackground: day.ui.scrollHover
    })
    expect(options.minimumContrastRatio).toBe(7)
    expect(options.fontSize).toBe(13)
    expect(swatchOf(day)).toEqual(['#dfe2e8', '#f4f5f7', '#0d1015', '#1c4298', '#7c4600'])
  })
})

describe('the theme between two starts', () => {
  it('is kept when applied and put back before the application loads', () => {
    const storage = memory()
    const applied = fakeRoot()
    applyAppearance(shippedAppearance('day'), applied, storage)
    expect(applied.set['--color-bg']).toBe('#f4f5f7')
    expect(applied.style.colorScheme).toBe('light')

    const restored = fakeRoot()
    runInNewContext(BOOT, { localStorage: storage, document: { documentElement: restored }, console })
    expect(restored.set).toEqual(applied.set)
    expect(restored.style.colorScheme).toBe('light')
  })

  it('puts back nothing that is not a colour of Drover, and survives what it cannot read', () => {
    const kept = { scheme: 'blue', variables: { '--color-bg': 'url(x)', 'background': '#ffffff', '--color-text': '#101010', '--other': '#ffffff' } }
    const restored = fakeRoot()
    runInNewContext(BOOT, { localStorage: memory({ 'drover.theme': JSON.stringify(kept) }), document: { documentElement: restored }, console })
    expect(restored.set).toEqual({ '--color-text': '#101010' })
    expect(restored.style.colorScheme).toBeUndefined()

    const errors = []
    for (const text of ['{', '4', '"x"', '{"variables": 3}']) {
      const untouched = fakeRoot()
      runInNewContext(BOOT, { localStorage: memory({ 'drover.theme': text }), document: { documentElement: untouched }, console: { error: (err) => errors.push(err) } })
      expect(untouched.set).toEqual({})
    }
    const first = fakeRoot()
    runInNewContext(BOOT, { localStorage: memory(), document: { documentElement: first }, console })
    expect(first.set).toEqual({})
  })
})

describe('choosing a theme', () => {
  async function started(search = '', initial = {}) {
    const api = createMockBackend(search)
    const state = { settings: DEFAULT_SETTINGS, key: { state: 'missing' }, machines: [], sessions: {}, status: {}, engine: {}, windows: {}, activeTab: {}, seen: {}, collapsed: [], ...initial }
    const actions = createFleetActions(api, state, memory())
    await actions.start()
    return { api, state, actions }
  }

  it('starts on the theme of the settings', async () => {
    expect((await started()).state.appearance).toEqual(shippedAppearance('night'))
    expect((await started('theme=ember')).state.appearance.name).toBe('ember')
    expect((await started('theme=sepia')).state.appearance.name).toBe('night')
  })

  it('hands over the theme read first, even the default one, to replace what start-up put back', async () => {
    const initial = shippedAppearance('night')
    const { state } = await started('', { appearance: initial })
    expect(state.appearance).toEqual(initial)
    expect(state.appearance).not.toBe(initial)
  })

  it('applies at once and is kept by the backend', async () => {
    const { api, state, actions } = await started()
    await actions.chooseTheme('day')
    expect(state.appearance).toEqual(shippedAppearance('day'))
    expect((await api.themeGet()).name).toBe('day')
    await expect(actions.chooseTheme('sepia')).rejects.toMatchObject({ code: 'invalid_input' })
    expect(state.appearance.name).toBe('day')
  })

  it('does not hand the terminals a new theme when nothing changed', async () => {
    const { state, actions } = await started('theme=day')
    const shown = state.appearance
    await actions.readAppearance()
    expect(state.appearance).toBe(shown)
  })

  it('starts the custom theme from the theme in use when the window opened, not from the ones passed over', async () => {
    const { state, actions } = await started('theme=sage')
    await actions.chooseTheme('day', 'sage')
    expect(state.settings.customTheme).toBeFalsy()
    await actions.chooseTheme('paper', 'sage')
    await actions.chooseTheme('custom', 'sage')
    expect(state.appearance).toMatchObject({ name: 'custom', base: 'sage', ui: SHIPPED.sage.ui, terminal: SHIPPED.sage.terminal })
    expect(state.settings.customTheme.base).toBe('sage')
  })

  it('keeps the custom colours already made when Custom is reached again', async () => {
    const { state, actions } = await started('theme=custom&custom=day')
    const edited = customOf(state.appearance)
    edited.ui.accent = '#ff00aa'
    await actions.customizeTheme(edited)
    await actions.chooseTheme('night', 'day')
    await actions.chooseTheme('custom', 'day')
    expect(state.appearance.ui.accent).toBe('#ff00aa')
  })

  it('tells colours that were edited from a theme as shipped', () => {
    const custom = customOf(shippedAppearance('day'))
    expect(isCustomEdited(custom)).toBe(false)
    custom.terminal.red = '#ff00aa'
    expect(isCustomEdited(custom)).toBe(true)
  })

  it('copies the theme shown the first time Custom is chosen, and keeps the custom values afterwards', async () => {
    const { state, actions } = await started('theme=sage')
    await actions.chooseTheme('custom')
    expect(state.appearance).toMatchObject({ name: 'custom', base: 'sage', ui: SHIPPED.sage.ui, terminal: SHIPPED.sage.terminal, ignored: [] })
    expect(state.settings.customTheme.base).toBe('sage')

    const edited = customOf(state.appearance)
    edited.ui.accent = '#ff00aa'
    await actions.customizeTheme(edited)
    expect(state.appearance.ui.accent).toBe('#ff00aa')
    await actions.chooseTheme('night')
    expect(state.settings.customTheme.ui.accent).toBe('#ff00aa')
    await actions.chooseTheme('custom')
    expect(state.appearance.ui.accent).toBe('#ff00aa')
  })

  it('refuses a custom theme that is not complete, and keeps the one shown', async () => {
    const { state, actions } = await started('theme=custom&custom=day')
    const complete = customOf(state.appearance)
    const withoutCyan = Object.fromEntries(Object.entries(complete.terminal).filter(([token]) => token !== 'cyan'))
    const refused = [
      [{ ...complete, base: 'custom' }, 'base'],
      [{ ...complete, ui: { ...complete.ui, accent: 'blue' } }, 'ui.accent'],
      [{ ...complete, ui: { ...complete.ui, accent: '#ff00aa80' } }, 'ui.accent'],
      [{ ...complete, ui: { ...complete.ui, glow: '#ffffff' } }, 'ui.glow'],
      [{ ...complete, terminal: withoutCyan }, 'terminal.cyan']
    ]
    for (const [custom, problem] of refused) {
      expect(customProblem(custom)).toBe(problem)
      await expect(actions.customizeTheme(custom)).rejects.toMatchObject({ code: 'invalid_input' })
    }
    expect(customProblem(complete)).toBe('')
    expect(customOf(state.appearance)).toEqual(complete)
  })

  it('shows which values of a hand-written custom theme were ignored', async () => {
    const { state } = await started('theme=custom&custom=day&typo=bleu')
    expect(state.appearance.ignored).toEqual(['ui.accent'])
    expect(state.appearance.ui.accent).toBe(SHIPPED.day.ui.accent)
  })
})
