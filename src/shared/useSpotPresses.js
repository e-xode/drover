import { computed, shallowRef, watch } from 'vue'
import { createPress } from './press'
import { createTapGuard } from './tapGuard'

export function useSpotPresses({ live, dictate, stop, send }) {
  const held = shallowRef(null)
  const shown = computed(() => held.value ?? live())
  const guard = createTapGuard()

  watch(
    () => `${Boolean(shown.value.place)} ${shown.value.paired} ${shown.value.arrow} ${shown.value.recording}`,
    () => guard.swap(),
    { flush: 'sync', immediate: true }
  )

  function pressOf(act) {
    return createPress({
      act,
      held: () => (held.value = shown.value),
      released: () => (held.value = null)
    })
  }

  function guarded(act) {
    if (guard.accepts()) {
      act()
    }
  }

  return {
    shown,
    mic: pressOf(() => (shown.value.recording ? stop() : guarded(dictate))),
    arrow: pressOf(() => guarded(send))
  }
}
