import { ref, watch } from 'vue'

export function useChoice({ draftId, wanted, finger, keyboard, swap }) {
  const choosing = ref(false)

  function show(value) {
    if (choosing.value !== value) {
      choosing.value = value
      swap()
    }
  }

  watch(
    [wanted, finger, keyboard],
    () => {
      if (!finger.value && !keyboard.value) {
        show(wanted.value)
      }
    },
    { immediate: true }
  )

  watch(draftId, () => show(wanted.value))

  return choosing
}
