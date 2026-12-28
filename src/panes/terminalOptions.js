import { terminalTheme } from '../shared/theme'

export function themeOptions(appearance) {
  return { theme: terminalTheme(appearance), minimumContrastRatio: appearance.minimumContrast }
}

export function terminalOptions({ fontFamily, fontSize, scrollback, cursorBlink }, appearance) {
  return {
    cursorBlink: Boolean(cursorBlink),
    fontFamily,
    fontSize,
    scrollback,
    ...themeOptions(appearance)
  }
}
