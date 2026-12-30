import { computed, nextTick, onBeforeUnmount, onMounted, reactive, watch } from 'vue'
import { createTapGuard } from './tapGuard'
import { edgesOf, hiddenWaits, MOSTLY_TAB, WHOLE_TAB } from './tabView'

export function useTabStrip({ strip, ids, active, visible, waits, touch = Boolean(globalThis.window?.matchMedia?.('(pointer: coarse)').matches) }) {
  const shares = reactive(new Map())
  const shareOf = (id) => shares.get(id) ?? 1
  const moved = createTapGuard()
  let observer = null

  const tabOf = (id) => strip.value?.querySelector(`[data-drag-id="${CSS.escape(id)}"]`)

  function seen(entries) {
    entries.forEach((entry) => shares.set(entry.target.dataset.dragId, entry.intersectionRatio))
  }

  function observe() {
    if (!observer) {
      return
    }
    observer.disconnect()
    strip.value?.querySelectorAll('[data-drag-id]').forEach((tab) => observer.observe(tab))
  }

  async function reveal() {
    await nextTick()
    if (touch && visible()) {
      tabOf(active())?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
    }
  }

  watch(active, () => moved.swap(), { flush: 'sync' })
  watch([active, visible], reveal)
  watch(
    () => ids().join(' '),
    () => nextTick(observe)
  )
  onMounted(() => {
    if (touch && globalThis.IntersectionObserver) {
      observer = new IntersectionObserver(seen, { root: strip.value, threshold: [0, MOSTLY_TAB, WHOLE_TAB] })
      observe()
      reveal()
    }
  })
  onBeforeUnmount(() => observer?.disconnect())

  return {
    edges: computed(() => edgesOf(ids(), shareOf)),
    hiddenWaiting: computed(() => hiddenWaits(ids(), shareOf, waits)),
    closes: () => !touch || moved.accepts()
  }
}
