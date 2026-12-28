import theme from './terminalTheme.json'

export function terminalOptions({ fontFamily, fontSize, scrollback, cursorBlink }) {
  return {
    cursorBlink: Boolean(cursorBlink),
    fontFamily,
    fontSize,
    scrollback,
    theme: theme.colors
  }
}
