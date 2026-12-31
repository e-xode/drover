export const HELD_BYTES_MAX = 2 * 1024 * 1024

export function createHeldOutput(terminal, { limit = HELD_BYTES_MAX, overflowed, caughtUp }) {
  let waiting = null
  let size = 0
  let releasing = 0
  let muting = false
  let muted = 0

  function released(silenced) {
    releasing -= 1
    if (silenced) {
      muted -= 1
    }
    caughtUp()
  }

  return {
    write(bytes) {
      if (!waiting) {
        terminal.write(bytes)
        return
      }
      waiting.push(bytes)
      size += bytes.length
      if (size > limit) {
        overflowed()
      }
    },
    hold() {
      waiting ||= []
    },
    release() {
      if (!waiting) {
        return
      }
      const held = waiting
      const silenced = muting
      waiting = null
      size = 0
      muting = false
      releasing += 1
      if (silenced) {
        muted += 1
      }
      held.forEach((bytes) => terminal.write(bytes))
      terminal.write('', () => queueMicrotask(() => released(silenced)))
    },
    mute() {
      muting = waiting !== null
    },
    muted: () => muted > 0,
    drop() {
      waiting = null
      size = 0
    },
    behind: () => waiting !== null || releasing > 0
  }
}
