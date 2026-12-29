import { ref } from 'vue'
import { isFullscreenShortcut } from './keyboard'

export function useFullscreen({ apply, userAgent, enabled = true }) {
  const available = enabled && !/android/i.test(userAgent)
  const fullscreen = ref(false)

  async function toggle() {
    const next = !fullscreen.value
    try {
      await apply(next)
      fullscreen.value = next
    } catch (err) {
      console.error(err)
    }
  }

  function onKeyDown(event) {
    if (available && isFullscreenShortcut(event)) {
      event.preventDefault()
      event.stopPropagation()
      return toggle()
    }
  }

  return { available, fullscreen, toggle, onKeyDown }
}
