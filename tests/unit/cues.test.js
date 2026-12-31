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
  context.createGain = () => ({ gain: { value: 0 }, connect: () => {} })
  return context
}

beforeEach(() => vi.useFakeTimers())
afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

describe('the sounds of hands-free', () => {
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
