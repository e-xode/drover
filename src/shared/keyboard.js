const WORD_ERASE = '\x17'

export function isFullscreenShortcut({ key, ctrlKey, altKey, metaKey, shiftKey }) {
  return key === 'F11' && !ctrlKey && !altKey && !metaKey && !shiftKey
}

export function wordEditSequence({ key, ctrlKey, altKey, metaKey, shiftKey }) {
  return key === 'Backspace' && ctrlKey && !altKey && !metaKey && !shiftKey ? WORD_ERASE : null
}

export function isCopyShortcut({ key, ctrlKey, altKey, shiftKey }) {
  return Boolean(ctrlKey && shiftKey) && !altKey && key.toLowerCase() === 'c'
}
