import { computed, watch } from 'vue'
import { createTapGuard, guardedAnswer } from './tapGuard'
import { useChoice } from './useChoice'
import { useHeld } from './useHeld'
import { useLingering } from './useLingering'

export function useAgentControls({ tabId, state, send, spot }) {
  const { finger, keyboard } = useHeld()
  const guard = createTapGuard()
  const waiting = computed(() => state() === 'waiting')
  const answering = useChoice({ draftId: tabId, wanted: waiting, finger, keyboard, swap: () => guard.swap() })
  const marked = computed(() => waiting.value && !answering.value)
  const lingering = useLingering({ key: tabId, state, finger, snapshot: () => spot() || null })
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

  return { waiting, answering, marked, lingering, press }
}
