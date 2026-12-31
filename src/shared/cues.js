import { within } from './within'

const LEVEL = 0.4
const RESUME_MS = 500
const CUES = {
  heard: [[660, 0.09], [990, 0.12]],
  sent: [[880, 0.09], [1175, 0.09], [1568, 0.16]],
  cancelled: [[660, 0.12], [440, 0.18]],
  unsent: [[330, 0.2], [0, 0.1], [330, 0.2], [0, 0.1], [262, 0.35]],
  ended: [[660, 0.15], [523, 0.15], [392, 0.25]]
}

function schedule(context, tones) {
  let at = context.currentTime
  for (const [frequency, seconds] of tones) {
    if (frequency) {
      const oscillator = context.createOscillator()
      const gain = context.createGain()
      oscillator.frequency.value = frequency
      gain.gain.value = LEVEL
      oscillator.connect(gain)
      gain.connect(context.destination)
      oscillator.start(at)
      oscillator.stop(at + seconds)
    }
    at += seconds
  }
  return (at - context.currentTime) * 1000
}

export function createCues(open = () => new AudioContext()) {
  let context = null
  let playing = Promise.resolve()
  let turn = 0

  function wake() {
    turn += 1
    try {
      context = context || open()
      context.resume()?.catch((err) => console.error(err))
    } catch (err) {
      console.error(err)
    }
  }

  function play(name) {
    turn += 1
    playing = sound(name)
    return playing
  }

  async function sound(name) {
    try {
      context = context || open()
      await within(context.resume(), RESUME_MS)
      const length = schedule(context, CUES[name])
      await new Promise((resolve) => setTimeout(resolve, length))
    } catch (err) {
      console.error(err)
    }
  }

  async function rest() {
    turn += 1
    const mine = turn
    await playing
    if (mine !== turn) {
      return
    }
    try {
      await context?.suspend()
    } catch (err) {
      console.error(err)
    }
  }

  return { wake, play, rest }
}

export const cues = createCues()
