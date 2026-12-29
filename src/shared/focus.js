export function focusTerminal(terminal, page = document) {
  const held = page.activeElement
  const typing = Boolean(held?.matches('input, textarea, select')) && !held.closest('.xterm')
  if (!typing && !page.querySelector('[role="dialog"]')) {
    terminal?.focus()
  }
}

export function muteKeyboard(area, touch = window.matchMedia('(pointer: coarse)').matches) {
  if (touch && area) {
    area.inputMode = 'none'
  }
}

export function unmuteKeyboard(area) {
  if (area?.inputMode === 'none') {
    area.inputMode = ''
    area.blur()
  }
}
