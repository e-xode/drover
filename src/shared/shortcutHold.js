import { HOLD_MS } from './press'

const HOLDING_KEYS = ['Control', 'Shift', 'Alt', 'Meta']

export function createShortcutHold({ matches, blocked, disabled, holdable, press, hold }) {
  let pending = null

  const usable = () => !blocked() && !disabled()

  function swallow(event) {
    event.preventDefault()
    event.stopPropagation()
  }

  function cancel() {
    if (pending) {
      clearTimeout(pending.timer)
      pending.spent = true
    }
  }

  function forget() {
    cancel()
    pending = null
  }

  function tap() {
    cancel()
    if (usable()) {
      press()
    }
  }

  function ripen() {
    if (!usable()) {
      cancel()
    } else if (holdable()) {
      cancel()
      hold()
    }
  }

  return {
    keydown(event) {
      if (pending && event.code === pending.code) {
        swallow(event)
        return
      }
      if (!matches(event) || blocked()) {
        return
      }
      swallow(event)
      if (event.repeat || disabled()) {
        return
      }
      forget()
      pending = { code: event.code, spent: false, timer: null }
      if (holdable()) {
        pending.timer = setTimeout(ripen, HOLD_MS)
      } else {
        tap()
      }
    },
    keyup(event) {
      if (!pending) {
        return
      }
      const released = event.code === pending.code
      if (released) {
        swallow(event)
      }
      if (!pending.spent && (released || HOLDING_KEYS.includes(event.key))) {
        tap()
      }
      if (released) {
        forget()
      }
    },
    cancel,
    blur: forget,
    stop: forget
  }
}
