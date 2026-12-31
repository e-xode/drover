import { watch } from 'vue'

const ANSWERS = /^(\r|[1-9])$/

export function useSelectionClosing({ shown, veiled, behind, end }) {
  watch(shown, (now) => {
    if (!now) {
      end()
    }
  })
  watch(veiled, (now) => {
    if (now) {
      end()
    }
  })

  function enter() {
    const stale = behind()
    end()
    return !stale
  }

  return {
    enter,
    key: (sequence) => enter() || !ANSWERS.test(sequence),
    typed: (text) => text !== '\r' || enter()
  }
}
