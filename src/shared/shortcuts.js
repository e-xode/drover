export const SHORTCUTS = [
  { name: 'fullscreen', keys: ['F11'], desktop: true },
  { name: 'copy', keys: ['ctrl', 'shift', 'C'] },
  { name: 'paste', keys: ['ctrl', 'V'] },
  { name: 'eraseWord', keys: ['ctrl', 'backspace'] },
  { name: 'escape', keys: ['esc'] },
  { name: 'enter', keys: ['enter'] }
]

export const NAMED_KEYS = ['ctrl', 'shift', 'backspace', 'esc', 'enter']

export function shortcutsFor({ fullscreen }) {
  return SHORTCUTS.filter((shortcut) => fullscreen || !shortcut.desktop)
}
