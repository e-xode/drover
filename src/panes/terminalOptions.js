import theme from './terminalTheme.json'

export function terminalOptions() {
  return {
    cursorBlink: true,
    fontFamily: theme.fontFamily,
    fontSize: theme.fontSize,
    scrollback: 5000,
    theme: theme.colors
  }
}
