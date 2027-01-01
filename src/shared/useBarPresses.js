import { computed, shallowRef, watch } from 'vue'
import { SLOP_PX, createPress } from './press'
import { createTapGuard } from './tapGuard'

export function useBarPresses({ live, dictate, stop, send, sleep, hold, abandon, hush }) {
  const held = shallowRef(null)
  const shown = computed(() => held.value ?? live())
  const guard = createTapGuard()
  const spent = createTapGuard()
  let hushedByHim = false

  watch(
    () => Boolean(shown.value.speaking),
    (speaking) => {
      if (speaking) {
        return
      }
      if (!hushedByHim) {
        spent.swap()
      }
      hushedByHim = false
    },
    { flush: 'sync' }
  )

  watch(
    () => `${Boolean(shown.value.place)} ${shown.value.paired} ${shown.value.arrow} ${shown.value.recording} ${Boolean(shown.value.awake)} ${Boolean(shown.value.transcribing)} ${Boolean(shown.value.unplaced)} ${Boolean(shown.value.answering)}`,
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

  const holdable = () => Boolean(shown.value.holds) && !shown.value.recording && !shown.value.awake && !shown.value.transcribing

  function mic(starting) {
    if (shown.value.recording) {
      stop()
    } else if (shown.value.speaking) {
      hushedByHim = true
      hush()
    } else if (shown.value.awake) {
      if (spent.accepts()) {
        sleep()
      }
    } else if (shown.value.transcribing) {
      guarded(abandon)
    } else {
      starting(dictate)
    }
  }

  const tapMic = () => mic(guarded)

  return {
    shown,
    holdable,
    key: () => mic((act) => act()),
    mic: pressOf(tapMic, { hold: () => guarded(hold), holdable }),
    arrow: pressOf(() => guarded(send), { slop: SLOP_PX })
  }
}
