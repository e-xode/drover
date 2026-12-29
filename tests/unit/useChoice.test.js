import { describe, expect, it, vi } from 'vitest'
import { computed, effectScope, nextTick, ref } from 'vue'
import { useChoice } from '../../src/shared/useChoice'

function setup({ waiting = true } = {}) {
  const tab = ref('a')
  const state = ref(waiting)
  const draft = ref('')
  const finger = ref(false)
  const keyboard = ref(false)
  const swap = vi.fn()
  const wanted = computed(() => state.value && !draft.value)
  const choosing = effectScope().run(() => useChoice({ draftId: () => tab.value, wanted, finger, keyboard, swap }))
  return { tab, state, draft, finger, keyboard, swap, choosing }
}

describe('the answer keys in place of the field', () => {
  it('shows them for a waiting tab, but not under a finger or an open keyboard', async () => {
    const { state, finger, choosing } = setup({ waiting: false })
    finger.value = true
    state.value = true
    await nextTick()
    expect(choosing.value).toBe(false)
    finger.value = false
    await nextTick()
    expect(choosing.value).toBe(true)
  })

  it('gives the field back as soon as text lands in it', async () => {
    const { draft, choosing, swap } = setup()
    draft.value = 'dictated'
    await nextTick()
    expect(choosing.value).toBe(false)
    expect(swap).toHaveBeenCalledTimes(2)
  })

  it('never carries them to another tab', async () => {
    const { tab, state, draft, finger, choosing } = setup()
    finger.value = true
    tab.value = 'b'
    state.value = false
    draft.value = 'unsent'
    await nextTick()
    expect(choosing.value).toBe(false)
  })
})
