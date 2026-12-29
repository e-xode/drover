function textFieldHeld(page) {
  const held = page.activeElement
  return held?.matches('input, textarea, select') && !held.closest('.xterm') ? held : null
}

export function leaveTextField(page = document) {
  textFieldHeld(page)?.blur()
}

export function focusTerminal(terminal, page = document) {
  if (!textFieldHeld(page) && !page.querySelector('[role="dialog"]')) {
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
