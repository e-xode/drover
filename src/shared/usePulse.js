import { onBeforeUnmount, onMounted, watch } from 'vue'
import { windowPulse } from './pulse'

const REDUCED = '(prefers-reduced-motion: reduce)'

export function useWindowPulse(names) {
  const pulse = windowPulse()
  const reduced = window.matchMedia(REDUCED)
  const held = new Map()

  function allow() {
    pulse.allow(!reduced.matches && document.visibilityState !== 'hidden')
  }

  function hold(wanted) {
    for (const [name, release] of held) {
      if (!wanted.includes(name)) {
        release()
        held.delete(name)
      }
    }
    for (const name of wanted) {
      if (!held.has(name)) {
        held.set(name, pulse.claim(name))
      }
    }
  }

  watch(() => names.value.join(' '), () => hold(names.value), { immediate: true })
  onMounted(() => {
    document.addEventListener('visibilitychange', allow)
    reduced.addEventListener('change', allow)
    allow()
  })
  onBeforeUnmount(() => {
    document.removeEventListener('visibilitychange', allow)
    reduced.removeEventListener('change', allow)
    hold([])
  })
}

export function usePulseWhile(name, condition) {
  let release = null

  function drop() {
    release?.()
    release = null
  }

  watch(
    condition,
    (on) => {
      if (on && !release) {
        release = windowPulse().claim(name)
      } else if (!on) {
        drop()
      }
    },
    { immediate: true }
  )
  onBeforeUnmount(drop)
}
