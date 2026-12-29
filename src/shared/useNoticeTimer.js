import { onBeforeUnmount, watch } from 'vue'
import { noticeDuration } from './notices'

export function useNoticeTimer(items, close) {
  let timer = null

  function stop() {
    clearTimeout(timer)
    timer = null
  }

  watch(items, (shown) => {
    stop()
    if (shown.length > 0) {
      timer = setTimeout(close, noticeDuration(shown))
    }
  })
  onBeforeUnmount(stop)
}
