export const SWAP_GUARD_MS = 500

export function createTapGuard(now = () => performance.now()) {
  let swapped = -Infinity
  return {
    swap() {
      swapped = now()
    },
    accepts() {
      return now() - swapped >= SWAP_GUARD_MS
    }
  }
}
