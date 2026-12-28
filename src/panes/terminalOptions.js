import theme from './terminalTheme.json'

export function terminalOptions({ fontFamily, fontSize, scrollback, cursorBlink }, windowsBuild = null) {
  return {
    cursorBlink: Boolean(cursorBlink),
    fontFamily,
    fontSize,
    scrollback,
    theme: theme.colors,
    ...(windowsBuild ? { windowsPty: { backend: 'conpty', buildNumber: windowsBuild } } : {})
  }
}
