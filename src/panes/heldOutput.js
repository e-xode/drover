export const HELD_BYTES_MAX = 2 * 1024 * 1024

export function createHeldOutput(terminal, { limit = HELD_BYTES_MAX, overflowed, caughtUp }) {
  let waiting = null
  let size = 0
  let releasing = 0

  function released() {
    releasing -= 1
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
      waiting = null
      size = 0
      releasing += 1
      held.forEach((bytes) => terminal.write(bytes))
      terminal.write('', released)
    },
    drop() {
      waiting = null
      size = 0
    },
    behind: () => waiting !== null || releasing > 0
  }
}
