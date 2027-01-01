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
    const frequency = { value: 0, ramps: [] }
    frequency.setValueAtTime = (value, at) => ((frequency.value = value), frequency.ramps.push(['set', value, at]))
    frequency.exponentialRampToValueAtTime = (value, at) => frequency.ramps.push(['exponential', value, at])
    const tone = { frequency, connect: () => {}, start: (at) => (tone.from = at), stop: (at) => (tone.to = at) }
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
  it.each([
    ['start', [740, 1109]],
    ['cancelled', [880, 659]],
    ['unsent', [988, 740, 587]]
  ])('plays the notes of « %s », rising in 4 ms and fading out', async (name, frequencies) => {
    const context = fakeContext()
    const played = createCues(() => context).play(name)
    await vi.runAllTimersAsync()
    await played
    expect(context.tones.map((tone) => tone.frequency.value)).toEqual(frequencies)
    for (const [index, { ramps }] of context.gains.entries()) {
      const { from, to } = context.tones[index]
      expect(ramps).toEqual([
        ['set', 0, from],
        ['linear', 0.25, from + 0.004],
        ['exponential', 0.001, to]
      ])
    }
  })

  it.each([
    ['sent', 1047, 1568, 0.1],
    ['ended', 1047, 698, 0.2]
  ])('slides one note for « %s »', async (name, from, to, seconds) => {
    const context = fakeContext()
    const played = createCues(() => context).play(name)
    await vi.runAllTimersAsync()
    await played
    expect(context.tones).toHaveLength(1)
    expect(context.tones[0].frequency.ramps).toEqual([
      ['set', from, 0],
      ['exponential', to, seconds]
    ])
  })

  it('keeps the notes and the loudness of the keyword sound', async () => {
    const context = fakeContext()
    const played = createCues(() => context).play('heard')
    await vi.runAllTimersAsync()
    await played
    expect(context.tones.map((tone) => tone.frequency.value)).toEqual([660, 990])
    expect(context.gains.map(({ gain, ramps }) => [gain.value, ramps])).toEqual([[0.4, []], [0.4, []]])
  })

  it('hushes the microphone once the output is awake, for the length of the sound and a margin', async () => {
    const done = []
    const context = fakeContext(async () => done.push('awake'))
    let hushed = null
    const played = createCues(() => context).play('start', (milliseconds) => {
      done.push(`hush ${Math.round(milliseconds)}`)
      return new Promise((resolve) => (hushed = resolve))
    })
    await vi.advanceTimersByTimeAsync(0)
    expect(done).toEqual(['awake', 'hush 280'])
    expect(context.tones).toHaveLength(0)
    hushed()
    await vi.runAllTimersAsync()
    await played
    expect(context.tones).toHaveLength(2)
  })

  it('still plays, and reports it, when the microphone cannot be hushed', async () => {
    const reported = vi.spyOn(console, 'error').mockImplementation(() => {})
    const failure = new Error('voice_failed')
    const context = fakeContext()
    const played = createCues(() => context).play('start', () => Promise.reject(failure))
    await vi.runAllTimersAsync()
    await played
    expect(context.tones).toHaveLength(2)
    expect(reported).toHaveBeenCalledWith(failure)
  })

  it('opens one context, woken by the tap that starts', async () => {
    const context = fakeContext()
    const open = vi.fn(() => context)
    const cues = createCues(open)
    cues.wake()
    const played = cues.play('cancelled')
    await vi.runAllTimersAsync()
    await played
    expect(open).toHaveBeenCalledOnce()
    expect(context.tones.map((tone) => tone.frequency.value)).toEqual([880, 659])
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
