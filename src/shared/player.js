import { within } from './within'

const RESUME_MS = 500
const LATE_MS = 2000

const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

export function createPlayer(open = () => new AudioContext()) {
  let context = null
  let turn = 0
  let plays = 0
  let finish = () => {}

  function stop() {
    turn += 1
    finish()
  }

  function sound(buffer) {
    return new Promise((resolve) => {
      const source = context.createBufferSource()
      const done = () => {
        clearTimeout(late)
        finish = () => {}
        source.onended = null
        source.stop()
        resolve()
      }
      const late = setTimeout(done, buffer.duration * 1000 + LATE_MS)
      finish = done
      source.buffer = buffer
      source.onended = done
      source.connect(context.destination)
      source.start()
    })
  }

  async function rest() {
    try {
      await context?.suspend()
    } catch (err) {
      console.error(err)
    }
  }

  function wake() {
    try {
      context = context || open()
      const asked = turn
      context
        .resume()
        .then(() => (asked === turn ? rest() : null))
        .catch((err) => console.error(err))
    } catch (err) {
      console.error(err)
    }
  }

  async function drain() {
    const seconds = (context.outputLatency || 0) + (context.baseLatency || 0)
    if (seconds) {
      await pause(seconds * 1000)
    }
  }

  async function play(bytes) {
    stop()
    plays += 1
    const mine = plays
    const asked = turn
    context = context || open()
    try {
      await within(context.resume(), RESUME_MS)
      const buffer = await context.decodeAudioData(bytes)
      if (asked === turn) {
        await sound(buffer)
        await drain()
      }
    } finally {
      if (mine === plays) {
        rest()
      }
    }
  }

  return { wake, play, stop }
}

export const player = createPlayer()
