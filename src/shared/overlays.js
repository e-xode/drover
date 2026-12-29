import { computed, onScopeDispose, ref, watch } from 'vue'

const covers = ref(0)

export const paneCovered = computed(() => covers.value > 0)

export function useCover(active = () => true) {
  let counted = false

  function count(on) {
    if (on !== counted) {
      counted = on
      covers.value += on ? 1 : -1
    }
  }

  watch(active, (on) => count(Boolean(on)), { immediate: true })
  onScopeDispose(() => count(false))
}
