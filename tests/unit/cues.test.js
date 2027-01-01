import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createCues } from '../../src/shared/cues'

function fakeContext(resume = async () => {}) {
  const context = { currentTime: 0, destination: {}, tones: [], resumed: 0 }
  context.resume = () => {
    context.resumed += 1
    return resume()
  }
  context.suspended = 0
  context.suspend = async () => (context.suspended += 1)
  context.createOscillator = () => {
    const tone = { frequency: { value: 0 }, connect: () => {}, start: (at) => (tone.from = at), stop: (at) => (tone.to = at) }
    context.tones.push(tone)
    return tone
  }
  context.gains = []
  context.createGain = () => {
    const ramps = []
    const gain = {
      value: 0,
      setValueAtTime: (value, at) => ramps.push(['set', value, at]),
      linearRampToValueAtTime: (value, at) => ramps.push(['linear', value, at]),
      exponentialRampToValueAtTime: (value, at) => ramps.push(['exponential', value, at])
    }
    context.gains.push({ gain, ramps })
    return { gain, connect: () => {} }
  }
  return context
}

beforeEach(() => vi.useFakeTimers())
afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

describe('the sounds of voice to text', () => {
  it('beeps once at the start, softer, rising in 4 ms and fading out', async () => {
    const context = fakeContext()
    const played = createCues(() => context).play('start')
    await vi.runAllTimersAsync()
    await played
    expect(context.tones.map((tone) => [tone.frequency.value, tone.from, tone.to])).toEqual([[1047, 0, 0.08]])
    expect(context.gains[0].ramps).toEqual([
      ['set', 0, 0],
      ['linear', 0.25, 0.004],
      ['exponential', 0.001, 0.08]
    ])
  })

  it.each([
    ['heard', [660, 990]],
    ['sent', [880, 1175, 1568]],
    ['cancelled', [660, 440]],
    ['unsent', [330, 330, 262]],
    ['ended', [660, 523, 392]]
  ])('keeps the notes and the loudness of « %s »', async (name, frequencies) => {
    const context = fakeContext()
    const played = createCues(() => context).play(name)
    await vi.runAllTimersAsync()
    await played
    expect(context.tones.map((tone) => tone.frequency.value)).toEqual(frequencies)
    expect(context.gains.map(({ gain, ramps }) => [gain.value, ramps])).toEqual(frequencies.map(() => [0.4, []]))
  })

  it('opens one context, woken by the tap that starts', async () => {
    const context = fakeContext()
    const open = vi.fn(() => context)
    const cues = createCues(open)
    cues.wake()
    const played = cues.play('sent')
    await vi.runAllTimersAsync()
    await played
    expect(open).toHaveBeenCalledOnce()
    expect(context.tones.map((tone) => tone.frequency.value)).toEqual([880, 1175, 1568])
  })

  it('leaves the silences of « not sent » silent', async () => {
    const context = fakeContext()
    const played = createCues(() => context).play('unsent')
    await vi.runAllTimersAsync()
    await played
    expect(context.tones).toHaveLength(3)
    expect(context.tones[1].from).toBeGreaterThan(context.tones[0].to)
  })

  it('never fails when there is no sound', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const cues = createCues(() => {
      throw new Error('no audio')
    })
    cues.wake()
    await expect(cues.play('heard')).resolves.toBeUndefined()
  })

  it('suspends the output once the last sound is over', async () => {
    const context = fakeContext()
    const cues = createCues(() => context)
    cues.play('ended')
    const rested = cues.rest()
    await vi.advanceTimersByTimeAsync(100)
    expect(context.suspended).toBe(0)
    await vi.runAllTimersAsync()
    await rested
    expect(context.suspended).toBe(1)
  })

  it('does not suspend an output woken again meanwhile', async () => {
    const context = fakeContext()
    const cues = createCues(() => context)
    cues.play('ended')
    const rested = cues.rest()
    cues.wake()
    await vi.runAllTimersAsync()
    await rested
    expect(context.suspended).toBe(0)
  })
})
