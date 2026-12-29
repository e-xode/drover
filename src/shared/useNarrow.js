import { onBeforeUnmount, ref } from 'vue'

const NARROW = '(max-width: 760px)'

export function useNarrow() {
  const query = globalThis.window?.matchMedia?.(NARROW)
  const narrow = ref(Boolean(query?.matches))
  const follow = () => (narrow.value = query.matches)
  query?.addEventListener('change', follow)
  onBeforeUnmount(() => query?.removeEventListener('change', follow))
  return narrow
}
