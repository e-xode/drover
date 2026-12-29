import { onScopeDispose, ref, watch } from 'vue'
import { SWAP_GUARD_MS } from './tapGuard'

export function useLingering({ key, state, finger, snapshot }) {
  const lingering = ref(null)
  let timer = null

  watch(
    () => [key(), state()],
    ([id, now], [before, was]) => {
      if (id !== before || now !== 'waiting') {
        lingering.value = null
      } else if (was !== 'waiting') {
        lingering.value = snapshot(was)
      }
    }
  )

  watch([lingering, finger], ([shown, down]) => {
    clearTimeout(timer)
    if (shown && !down) {
      timer = setTimeout(() => (lingering.value = null), SWAP_GUARD_MS)
    }
  })

  onScopeDispose(() => clearTimeout(timer))

  return lingering
}
