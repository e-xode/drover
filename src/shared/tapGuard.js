export const SWAP_GUARD_MS = 500

export function guardedFromNow(act, now) {
  const guard = createTapGuard(now)
  guard.swap()
  return (...args) => {
    if (guard.accepts()) {
      act(...args)
    }
  }
}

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

const MOVES = ['\x1b[A', '\x1b[B']

export function guardedAnswer(guard, send, sequence) {
  if (!guard.accepts()) {
    return
  }
  send(sequence)
  if (!MOVES.includes(sequence)) {
    guard.swap()
  }
}
