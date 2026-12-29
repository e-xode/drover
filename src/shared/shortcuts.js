export const SHORTCUTS = [
  { name: 'fullscreen', combos: [['F11']], desktop: true },
  { name: 'copy', combos: [['ctrl', 'shift', 'C']] },
  { name: 'paste', combos: [['ctrl', 'V'], ['ctrl', 'shift', 'V']] },
  { name: 'eraseWord', combos: [['ctrl', 'backspace']] },
  { name: 'moveTab', combos: [['alt', 'left'], ['alt', 'right']] },
  { name: 'escape', combos: [['esc']] },
  { name: 'enter', combos: [['enter']] }
]

export const NAMED_KEYS = ['ctrl', 'shift', 'alt', 'left', 'right', 'backspace', 'esc', 'enter']

export function shortcutsFor({ fullscreen }) {
  return SHORTCUTS.filter((shortcut) => fullscreen || !shortcut.desktop)
}
