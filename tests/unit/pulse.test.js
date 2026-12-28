import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { TRACKS, createPulse } from '../../src/shared/pulse'

function setup() {
  const root = { dataset: {} }
  const setTimer = vi.fn(setTimeout)
  const clearTimer = vi.fn(clearTimeout)
  const pulse = createPulse({ root, setTimer, clearTimer, now: () => Date.now() })
  return { root, pulse, setTimer, clearTimer }
}

describe('the one timer of the window', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it('does not run while nothing moves', () => {
    const { pulse, setTimer } = setup()
    expect(pulse.isRunning()).toBe(false)
    expect(setTimer).not.toHaveBeenCalled()
    expect(vi.getTimerCount()).toBe(0)
  })

  it('starts with the first mark that moves and stops with the last', () => {
    const { pulse, root } = setup()
    const one = pulse.claim('working')
    const other = pulse.claim('working')
    expect(pulse.isRunning()).toBe(true)
    expect(vi.getTimerCount()).toBe(1)
    one()
    one()
    expect(pulse.isRunning()).toBe(true)
    vi.advanceTimersByTime(5000)
    expect(root.dataset.step).toBe('2')
    other()
    expect(pulse.isRunning()).toBe(false)
    expect(vi.getTimerCount()).toBe(0)
    expect(root.dataset).toEqual({})
  })

  it('rests whole for five seconds, then goes down to one stone and back', () => {
    const { pulse, root } = setup()
    pulse.claim('working')
    const seen = []
    for (let elapsed = 0; elapsed < 10000; elapsed += 1250) {
      seen.push(root.dataset.step ?? 'whole')
      vi.advanceTimersByTime(1250)
    }
    expect(seen).toEqual(['whole', 'whole', 'whole', 'whole', '2', '1', '1', '2'])
    expect(root.dataset.step).toBeUndefined()
  })

  it('wakes four times per cycle for any number of working marks', () => {
    const { pulse, setTimer } = setup()
    Array.from({ length: 6 }, () => pulse.claim('working'))
    setTimer.mockClear()
    vi.advanceTimersByTime(10000)
    expect(setTimer).toHaveBeenCalledTimes(4)
  })

  it('keeps a single timer for every kind of mark', () => {
    const { pulse, root } = setup()
    pulse.claim('working')
    pulse.claim('waiting')
    pulse.claim('failed')
    pulse.claim('loading')
    expect(vi.getTimerCount()).toBe(1)
    expect(pulse.tracks()).toEqual(['working', 'waiting', 'failed', 'loading'])
    vi.advanceTimersByTime(2700)
    expect(vi.getTimerCount()).toBe(1)
    expect(root.dataset).toEqual({ wait: 'up', fail: 'dim', load: '3' })
  })

  it('lifts the stone of a waiting mark briefly every three seconds', () => {
    const { pulse, root } = setup()
    pulse.claim('waiting')
    vi.advanceTimersByTime(2599)
    expect(root.dataset.wait).toBeUndefined()
    vi.advanceTimersByTime(1)
    expect(root.dataset.wait).toBe('up')
    vi.advanceTimersByTime(400)
    expect(root.dataset.wait).toBeUndefined()
    vi.advanceTimersByTime(2600)
    expect(root.dataset.wait).toBe('up')
  })

  it('stops when the window is hidden or motion is reduced, and starts again from rest', () => {
    const { pulse, root } = setup()
    pulse.claim('working')
    pulse.claim('failed')
    vi.advanceTimersByTime(6100)
    expect(root.dataset).toEqual({ step: '2', fail: 'dim' })
    pulse.allow(false)
    expect(pulse.isRunning()).toBe(false)
    expect(vi.getTimerCount()).toBe(0)
    expect(root.dataset).toEqual({})
    const late = pulse.claim('waiting')
    const loader = pulse.claim('loading')
    expect(pulse.isRunning()).toBe(false)
    expect(root.dataset).toEqual({})
    late()
    loader()
    pulse.allow(true)
    expect(pulse.isRunning()).toBe(true)
    expect(vi.getTimerCount()).toBe(1)
    expect(root.dataset).toEqual({})
  })

  it('names one attribute per track', () => {
    const attributes = Object.values(TRACKS).map((track) => track.attribute)
    expect(new Set(attributes).size).toBe(attributes.length)
  })
})
