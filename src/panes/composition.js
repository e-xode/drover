export function placeComposition({ left, top, screenHeight }, heightWith) {
  if (top + heightWith(left) <= screenHeight) {
    return { indent: left, top }
  }
  return { indent: 0, top: Math.max(0, Math.min(top, screenHeight - heightWith(0))) }
}

export function createComposition(terminal, { coarse, intercept = () => false, changed = () => {} }) {
  const textarea = terminal.textarea
  const screen = terminal.element.querySelector('.xterm-screen')
  const helpers = terminal.element.querySelector('.xterm-helpers')
  const view = terminal.element.querySelector('.composition-view')
  let start = null
  let round = 0
  let composing = false
  let placed = ''

  function unwrap() {
    placed = ''
    helpers.classList.remove('composition-wrapped')
  }

  function place(name, value) {
    helpers.style.setProperty(`--composition-${name}`, `${value}px`)
  }

  function heightWith(indent) {
    place('indent', indent)
    return Math.min(view.scrollHeight, screen.clientHeight)
  }

  function layout() {
    if (!composing) {
      return
    }
    const key = [view.textContent, view.style.left, view.style.top, screen.clientWidth, screen.clientHeight].join('|')
    if (key === placed) {
      return
    }
    unwrap()
    placed = key
    const left = parseFloat(view.style.left) || 0
    if (left + view.offsetWidth <= screen.clientWidth) {
      return
    }
    const top = parseFloat(view.style.top) || 0
    helpers.classList.add('composition-wrapped')
    place('width', screen.clientWidth)
    place('room', screen.clientHeight)
    place('row', parseFloat(view.style.height) || 0)
    place('left', left)
    const spot = placeComposition({ left, top, screenHeight: screen.clientHeight }, heightWith)
    place('indent', spot.indent)
    place('top', spot.top)
    view.scrollTop = view.scrollHeight
  }

  function started() {
    start = textarea.value.length
    round += 1
    composing = true
    unwrap()
  }

  function ended() {
    const finished = round
    composing = false
    unwrap()
    changed()
    setTimeout(() => {
      if (finished === round) {
        start = null
      }
    }, 0)
  }

  function flush() {
    if (start === null) {
      return
    }
    const text = textarea.value.substring(start)
    textarea.value = textarea.value.substring(0, start)
    start = null
    if (text) {
      terminal.input(text)
    }
  }

  function restartKeyboard() {
    terminal.blur()
    terminal.focus()
  }

  function typed() {
    if (!composing || start === null) {
      return
    }
    const text = textarea.value.substring(start)
    if (text && intercept(text)) {
      textarea.value = textarea.value.substring(0, start)
      start = null
      setTimeout(restartKeyboard, 0)
    }
    changed()
  }

  function blurred() {
    if (coarse) {
      flush()
    }
  }

  textarea.addEventListener('compositionstart', started)
  textarea.addEventListener('compositionupdate', layout)
  textarea.addEventListener('input', typed)
  textarea.addEventListener('compositionend', ended)
  textarea.addEventListener('blur', blurred, true)
  const rendered = terminal.onRender(layout)

  return {
    composed: () => (composing && start !== null ? textarea.value.length - start : 0),
    finish() {
      if (start !== null) {
        flush()
        terminal.blur()
      }
    },
    dispose() {
      textarea.removeEventListener('compositionstart', started)
      textarea.removeEventListener('compositionupdate', layout)
      textarea.removeEventListener('input', typed)
      textarea.removeEventListener('compositionend', ended)
      textarea.removeEventListener('blur', blurred, true)
      rendered.dispose()
    }
  }
}
