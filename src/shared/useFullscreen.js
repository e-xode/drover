import { ref } from 'vue'
import { isFullscreenShortcut } from './keyboard'

export function useFullscreen({ apply, userAgent }) {
  const available = !/android/i.test(userAgent)
  const fullscreen = ref(false)

  async function toggle() {
    fullscreen.value = !fullscreen.value
    try {
      await apply(fullscreen.value)
    } catch (err) {
      console.error(err)
    }
  }

  function onKeyDown(event) {
    if (available && isFullscreenShortcut(event)) {
      event.preventDefault()
      event.stopPropagation()
      toggle()
    }
  }

  return { available, fullscreen, toggle, onKeyDown }
}
