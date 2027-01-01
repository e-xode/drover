import { within } from './within'

const HELD_LEVEL = 0.4
const ATTACK_S = 0.004
const FLOOR = 0.001
const RESUME_MS = 500
const CUES = {
  start: [[740, 0.05, 0.25], [1109, 0.08, 0.25]],
  sent: [[1047, 0.1, 0.25, 1568]],
  cancelled: [[880, 0.06, 0.25], [659, 0.08, 0.25]],
  unsent: [[988, 0.06, 0.25], [740, 0.06, 0.25], [587, 0.14, 0.25]],
  ended: [[1047, 0.2, 0.25, 698]]
}

export function cueLength(name) {
  return Math.ceil(CUES[name].reduce((total, [, seconds]) => total + seconds, 0) * 1000)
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
