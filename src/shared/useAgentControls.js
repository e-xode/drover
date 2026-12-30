import { computed, watch } from 'vue'
import { createTapGuard, guardedAnswer } from './tapGuard'
import { useChoice } from './useChoice'
import { useHeld } from './useHeld'

export function useAgentControls({ tabId, state, send, busy }) {
  const { finger, keyboard } = useHeld()
  const guard = createTapGuard()
  const waiting = computed(() => state() === 'waiting')
  const wanted = computed(() => waiting.value && !busy())
  const answering = useChoice({ draftId: tabId, wanted, finger, keyboard, swap: () => guard.swap() })
  const marked = computed(() => waiting.value && !answering.value)
  let asked = waiting.value

  watch([waiting, finger], () => {
    if (asked !== waiting.value && !finger.value) {
      asked = waiting.value
      guard.swap()
    }
  })

  watch(tabId, () => (asked = waiting.value))

  function press(sequence) {
    guardedAnswer(guard, send, sequence)
  }

  return { waiting, answering, marked, press }
}
