import { ref, watch } from 'vue'
import { arrivesDone, isFinished } from './states'

const REDUCED = '(prefers-reduced-motion: reduce)'

function isWatched() {
  return document.visibilityState !== 'hidden' && !window.matchMedia(REDUCED).matches
}

export function useArrival(name, finished, strokes) {
  const arriving = ref(false)
  let drawn = 0
  let known = finished()

  function strokeEnded() {
    drawn += 1
    if (drawn >= strokes) {
      arriving.value = false
    }
  }

  watch(
    () => [name(), finished().join(' ')],
    () => {
      const now = finished()
      if (!isFinished(name())) {
        arriving.value = false
      } else if (!arriving.value && arrivesDone(name(), now, known) && isWatched()) {
        drawn = 0
        arriving.value = true
      }
      known = now
    }
  )

  return { arriving, strokeEnded }
}
