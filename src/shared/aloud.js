import { ref } from 'vue'

export const REOPEN_MS = 300

export function createAloud() {
  const sounding = ref(false)
  let holds = 0
  let reopening = null

  function hold() {
    holds += 1
    clearTimeout(reopening)
    sounding.value = true
    let held = true
    return () => {
      if (!held) {
        return
      }
      held = false
      holds -= 1
      if (!holds) {
        reopening = setTimeout(() => (sounding.value = false), REOPEN_MS)
      }
    }
  }

  return { sounding, hold }
}

export const aloud = createAloud()
