import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { createTapGuard } from './tapGuard'
import { useChoice } from './useChoice'
import { useHeld } from './useHeld'

const STOP_REST_MS = 1000

export function useAgentControls({ tabId, state, send }) {
  const { finger, keyboard } = useHeld()
  const guard = createTapGuard()
  const stopping = ref(false)
  const stopRests = ref(false)
  let stopTimer = null
  const waiting = computed(() => state() === 'waiting')
  const answering = useChoice({ draftId: tabId, wanted: waiting, finger, keyboard, swap: () => guard.swap() })
  const marked = computed(() => waiting.value && !answering.value)

  watch(
    [() => state() === 'working', finger],
    ([working]) => {
      if (stopping.value !== working && !finger.value) {
        stopping.value = working
        guard.swap()
      }
    },
    { immediate: true }
  )

  watch(tabId, () => (stopping.value = state() === 'working'))

  function press(sequence) {
    if (guard.accepts()) {
      send(sequence)
    }
  }

  function stop() {
    if (!guard.accepts()) {
      return
    }
    send('\x1b')
    stopRests.value = true
    stopTimer = setTimeout(() => (stopRests.value = false), STOP_REST_MS)
  }

  onBeforeUnmount(() => clearTimeout(stopTimer))

  return { waiting, answering, marked, stopping, stopRests, press, stop }
}
