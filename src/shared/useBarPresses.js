import { computed, ref, shallowRef, watch } from 'vue'
import { SLOP_PX, createPress } from './press'
import { createTapGuard } from './tapGuard'

export function useBarPresses({ live, dictate, stop, send, sleep, hold, abandon }) {
  const held = shallowRef(null)
  const shown = computed(() => held.value ?? live())
  const guard = createTapGuard()

  watch(
    () => `${Boolean(shown.value.place)} ${shown.value.paired} ${shown.value.arrow} ${shown.value.recording} ${Boolean(shown.value.awake)} ${Boolean(shown.value.transcribing)} ${Boolean(shown.value.unplaced)}`,
    () => guard.swap(),
    { flush: 'sync', immediate: true }
  )

  function pressOf(act, long = {}) {
    return createPress({
      act,
      held: () => (held.value = shown.value),
      released: () => (held.value = null),
      ...long
    })
  }

  function guarded(act) {
    if (guard.accepts()) {
      act()
    }
  }

  const ripe = ref(false)
  const holdable = () => Boolean(shown.value.holds) && !shown.value.recording && !shown.value.awake

  function mic(starting) {
    if (shown.value.recording) {
      stop()
    } else if (shown.value.awake) {
      sleep()
    } else if (shown.value.transcribing) {
      guarded(abandon)
    } else {
      starting(dictate)
    }
  }

  const tapMic = () => mic(guarded)

  return {
    shown,
    ripe,
    key: () => mic((act) => act()),
    mic: pressOf(tapMic, {
      hold: () => (holdable() ? guarded(hold) : tapMic()),
      ripe: (now) => (ripe.value = now && holdable())
    }),
    arrow: pressOf(() => guarded(send), { slop: SLOP_PX })
  }
}
