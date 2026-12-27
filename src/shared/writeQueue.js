function joined(parts) {
  if (parts.length === 1) {
    return parts[0]
  }
  const whole = new Uint8Array(parts.reduce((length, part) => length + part.length, 0))
  let offset = 0
  for (const part of parts) {
    whole.set(part, offset)
    offset += part.length
  }
  return whole
}

const PIECE_BYTES = 32 * 1024

export function createWriteQueue(send) {
  let waiting = []
  let sending = false
  let draining = Promise.resolve()
  const watchers = new Set()

  async function sendInPieces(batch) {
    for (let offset = 0; offset < batch.length; offset += PIECE_BYTES) {
      await send(batch.subarray(offset, offset + PIECE_BYTES))
      watchers.forEach((progressed) => progressed())
    }
  }

  async function drain() {
    sending = true
    while (waiting.length > 0) {
      const batch = joined(waiting)
      waiting = []
      try {
        await sendInPieces(batch)
      } catch (err) {
        console.error(err)
      }
    }
    sending = false
  }

  return {
    push(bytes) {
      waiting.push(bytes)
      if (!sending) {
        draining = drain()
      }
    },
    whenEmpty(stallMs) {
      let timer = null
      let giveUp = null
      const stalled = new Promise((resolve) => {
        giveUp = resolve
      })
      const progressed = () => {
        clearTimeout(timer)
        timer = setTimeout(giveUp, stallMs)
      }
      watchers.add(progressed)
      progressed()
      return Promise.race([draining, stalled]).finally(() => {
        clearTimeout(timer)
        watchers.delete(progressed)
      })
    }
  }
}
