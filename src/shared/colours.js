const OPAQUE = /^#[0-9a-f]{6}$/i
const OPAQUE_OR_TRANSLUCENT = /^#[0-9a-f]{6}([0-9a-f]{2})?$/i
const TRANSLUCENT_TOKEN = 'overlay'

export function isColour(token, value) {
  return typeof value === 'string' && (token === TRANSLUCENT_TOKEN ? OPAQUE_OR_TRANSLUCENT : OPAQUE).test(value)
}

export function luminance(colour) {
  const [red, green, blue] = [1, 3, 5].map((at) => {
    const part = parseInt(colour.slice(at, at + 2), 16) / 255
    return part <= 0.03928 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4
  })
  return 0.2126 * red + 0.7152 * green + 0.0722 * blue
}

function variableName(token) {
  return `--color-${token.replace(/[A-Z]/g, (letter) => `-${letter.toLowerCase()}`)}`
}

export function cssVariables(appearance) {
  const colours = [...Object.entries(appearance.ui), ['terminalBg', appearance.terminal.background]]
  return Object.fromEntries(
    colours.filter(([token, value]) => isColour(token, value)).map(([token, value]) => [variableName(token), value])
  )
}
