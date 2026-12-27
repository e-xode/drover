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

export function createWriteQueue(send) {
  let waiting = []
  let sending = false
  let draining = Promise.resolve()

  async function drain() {
    sending = true
    while (waiting.length > 0) {
      const batch = joined(waiting)
      waiting = []
      try {
        await send(batch)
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
    whenEmpty(limitMs) {
      let timer = null
      const limit = new Promise((resolve) => {
        timer = setTimeout(resolve, limitMs)
      })
      return Promise.race([draining, limit]).finally(() => clearTimeout(timer))
    }
  }
}
