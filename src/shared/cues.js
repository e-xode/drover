import { within } from './within'

const HELD_LEVEL = 0.4
const ATTACK_S = 0.004
const FLOOR = 0.001
const RESUME_MS = 500
const HUSH_MARGIN_MS = 250
const CUES = {
  start: [[740, 0.05, 0.25], [1109, 0.08, 0.25]],
  sent: [[1047, 0.1, 0.25, 1568]],
  cancelled: [[880, 0.06, 0.25], [659, 0.08, 0.25]],
  unsent: [[988, 0.06, 0.25], [740, 0.06, 0.25], [587, 0.14, 0.25]],
  ended: [[1047, 0.2, 0.25, 698]]
}

function cueMilliseconds(name) {
  return CUES[name].reduce((total, [, seconds]) => total + seconds * 1000, 0)
}

function shape(gain, at, seconds, peak) {
  if (!peak) {
    gain.value = HELD_LEVEL
    return
  }
  gain.setValueAtTime(0, at)
  gain.linearRampToValueAtTime(peak, at + ATTACK_S)
  gain.exponentialRampToValueAtTime(FLOOR, at + seconds)
}

function pitch(parameter, at, seconds, frequency, glide) {
  if (!glide) {
    parameter.value = frequency
    return
  }
  parameter.setValueAtTime(frequency, at)
  parameter.exponentialRampToValueAtTime(glide, at + seconds)
}

function schedule(context, tones) {
  let at = context.currentTime
  for (const [frequency, seconds, peak, glide] of tones) {
    const oscillator = context.createOscillator()
    const gain = context.createGain()
    pitch(oscillator.frequency, at, seconds, frequency, glide)
    shape(gain.gain, at, seconds, peak)
    oscillator.connect(gain)
    gain.connect(context.destination)
    oscillator.start(at)
    oscillator.stop(at + seconds)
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

  function play(name, hush) {
    turn += 1
    playing = sound(name, hush)
    return playing
  }

  async function hushed(name, hush) {
    try {
      return (await hush?.(cueMilliseconds(name) + HUSH_MARGIN_MS)) !== false
    } catch (err) {
      console.error(err)
      return true
    }
  }

  async function sound(name, hush) {
    try {
      context = context || open()
      await within(context.resume(), RESUME_MS)
      if (!(await hushed(name, hush))) {
        return
      }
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
