export const KEYBOARD_PX = 150

export function whenKeyboardHides(act, view = window) {
  let { innerWidth: width, innerHeight: height } = view
  function resized() {
    const hidden = view.innerWidth === width && view.innerHeight - height > KEYBOARD_PX
    width = view.innerWidth
    height = view.innerHeight
    if (hidden) {
      act()
    }
  }
  view.addEventListener('resize', resized)
  return () => view.removeEventListener('resize', resized)
}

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
