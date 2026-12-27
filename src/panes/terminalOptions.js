import theme from './terminalTheme.json'

export function terminalOptions({ fontFamily, fontSize, scrollback }) {
  return {
    cursorBlink: true,
    fontFamily,
    fontSize,
    scrollback,
    theme: theme.colors
  }
}
