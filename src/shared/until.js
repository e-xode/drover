import { watch } from 'vue'

export function until(check, ms) {
  return new Promise((resolve) => {
    let unwatch = () => {}
    let timer = null
    function settle(value) {
      clearTimeout(timer)
      unwatch()
      resolve(value)
    }
    const now = check()
    if (now) {
      resolve(now)
      return
    }
    timer = setTimeout(() => settle(false), ms)
    unwatch = watch(check, (value) => value && settle(value), { flush: 'sync' })
  })
}
