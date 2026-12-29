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

const FIND_LETTERS = ['f', 'g']

export function isFindShortcut({ key, ctrlKey, altKey }) {
  return key === 'F3' || (Boolean(ctrlKey) && !altKey && FIND_LETTERS.includes(key.toLowerCase()))
}

export function keepFindBarClosed(event) {
  if (isFindShortcut(event)) {
    event.preventDefault()
  }
}

const MOVE_STEPS = { x: { ArrowLeft: -1, ArrowRight: 1 }, y: { ArrowUp: -1, ArrowDown: 1 } }

export function moveStep({ key, ctrlKey, altKey, metaKey, shiftKey }, axis = 'x') {
  return altKey && !ctrlKey && !metaKey && !shiftKey ? MOVE_STEPS[axis][key] || 0 : 0
}
