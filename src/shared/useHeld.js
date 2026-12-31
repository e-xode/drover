import { onBeforeUnmount, onMounted, ref } from 'vue'
import { KEYBOARD_PX } from './focus'

const RELEASE_MS = 50

export function opensKeyboard(element) {
  return Boolean(element?.matches?.('input, textarea')) && element.inputMode !== 'none'
}

export function createHeld({ view, page, finger, keyboard }) {
  let height = view.innerHeight
  let release = null

  const listeners = [
    [
      view,
      'touchstart',
      () => {
        clearTimeout(release)
        finger.value = true
      }
    ],
    [view, 'touchend', lifted],
    [view, 'touchcancel', lifted],
    [page, 'focusin', (event) => (keyboard.value = opensKeyboard(event.target))],
    [page, 'focusout', () => (keyboard.value = false)],
    [view, 'resize', resized]
  ]

  function lifted(event) {
    if (event.touches.length === 0) {
      release = setTimeout(() => (finger.value = false), RELEASE_MS)
    }
  }

  function resized() {
    const now = view.innerHeight
    if (now - height > KEYBOARD_PX) {
      keyboard.value = false
    } else if (height - now > KEYBOARD_PX) {
      keyboard.value = opensKeyboard(page.activeElement)
    }
    height = now
  }

  keyboard.value = opensKeyboard(page.activeElement)
  for (const [target, type, listener] of listeners) {
    target.addEventListener(type, listener, { capture: true, passive: true })
  }
  return () => {
    clearTimeout(release)
    for (const [target, type, listener] of listeners) {
      target.removeEventListener(type, listener, { capture: true })
    }
  }
}

export function useHeld() {
  const finger = ref(false)
  const keyboard = ref(false)
  let dispose = null
  onMounted(() => (dispose = createHeld({ view: window, page: document, finger, keyboard })))
  onBeforeUnmount(() => dispose?.())
  return { finger, keyboard }
}
