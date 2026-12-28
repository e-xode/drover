import day from '../../themes/day.json'
import modernDark from '../../themes/modernDark.json'
import modernLight from '../../themes/modernLight.json'
import night from '../../themes/night.json'
import solarizedLight from '../../themes/solarizedLight.json'

const INTERFACE_OF_TERMINAL = 5

export const CUSTOM = 'custom'
export const DEFAULT_THEME = 'night'
export const SHIPPED = Object.freeze({ night, day, modernDark, modernLight, solarizedLight })
export const SHIPPED_NAMES = Object.freeze(Object.keys(SHIPPED))
export const THEME_NAMES = Object.freeze([...SHIPPED_NAMES, CUSTOM])
export const UI_TOKENS = Object.freeze(Object.keys(night.ui))
export const TERMINAL_TOKENS = Object.freeze(Object.keys(night.terminal))
export const SCREEN_TOKENS = Object.freeze(TERMINAL_TOKENS.slice(0, INTERFACE_OF_TERMINAL))
export const ANSI_TOKENS = Object.freeze(TERMINAL_TOKENS.slice(INTERFACE_OF_TERMINAL))
export const TOKEN_GROUPS = Object.freeze({ ui: UI_TOKENS, terminal: TERMINAL_TOKENS })
