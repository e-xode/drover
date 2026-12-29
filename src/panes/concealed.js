import { luminance } from '../shared/colours'

const ANSI = ['black', 'red', 'green', 'yellow', 'blue', 'magenta', 'cyan', 'white']
const NAMES = [...ANSI, ...ANSI.map((name) => `bright${name[0].toUpperCase()}${name.slice(1)}`)]
const BRIGHT = ANSI.length
const CUBE = [0, 95, 135, 175, 215, 255]
const CUBE_START = 16
const GREY_START = 232
const COLOUR_CODES = [4, 10, 11]
const MIN_CONTRAST = 1.5

const hex = (value) => `#${value.toString(16).padStart(6, '0')}`

function indexed(theme, index) {
  if (index < CUBE_START) {
    return theme[NAMES[index]]?.toLowerCase()
  }
  if (index >= GREY_START) {
    return hex((8 + (index - GREY_START) * 10) * 0x010101)
  }
  const cube = index - CUBE_START
  const level = (step) => CUBE[Math.floor(cube / step) % CUBE.length]
  return hex(level(36) * 0x10000 + level(6) * 0x100 + level(1))
}

function paint(theme, { rgb, palette, value }, fallback) {
  if (rgb) {
    return hex(value)
  }
  return palette ? indexed(theme, value) : theme[fallback]?.toLowerCase()
}

function unreadable(ink, paper) {
  if (!ink || !paper) {
    return ink === paper
  }
  const [dark, light] = [luminance(ink), luminance(paper)].sort((a, b) => a - b)
  return (light + 0.05) / (dark + 0.05) < MIN_CONTRAST
}

export function isConcealed(cell, theme) {
  if (cell.isInvisible()) {
    return true
  }
  const fore = { rgb: cell.isFgRGB(), palette: cell.isFgPalette(), value: cell.getFgColor(), fallback: 'foreground' }
  const back = { rgb: cell.isBgRGB(), palette: cell.isBgPalette(), value: cell.getBgColor(), fallback: 'background' }
  const [ink, paper] = cell.isInverse() ? [back, fore] : [fore, back]
  const under = paint(theme, paper, paper.fallback)
  const brightened = cell.isBold() && ink.palette && ink.value < BRIGHT
  return (
    unreadable(paint(theme, ink, ink.fallback), under) ||
    (brightened && unreadable(indexed(theme, ink.value + BRIGHT), under))
  )
}

const namesColour = (data) => data.split(';').some((part) => part !== '?' && !/^\d*$/.test(part))

export function createConcealment(terminal) {
  let repainted = false
  const handlers = COLOUR_CODES.map((code) =>
    terminal.parser.registerOscHandler(code, (data) => {
      repainted ||= namesColour(data)
      return false
    })
  )
  return {
    hidden: (cell) => repainted || isConcealed(cell, terminal.options.theme ?? {}),
    dispose: () => handlers.forEach((handler) => handler.dispose())
  }
}
