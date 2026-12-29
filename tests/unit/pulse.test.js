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
    vi.advanceTimersByTime(500)
    expect(root.dataset.step).toBe('2')
    other()
    expect(pulse.isRunning()).toBe(false)
    expect(vi.getTimerCount()).toBe(0)
    expect(root.dataset).toEqual({})
  })

  it('lights the stones first in, first out, then rests grey', () => {
    const { pulse, root } = setup()
    pulse.claim('working')
    const seen = []
    for (let elapsed = 0; elapsed < 5000; elapsed += 500) {
      seen.push(root.dataset.step ?? 'rest')
      vi.advanceTimersByTime(500)
    }
    expect(seen).toEqual(['1', '2', '3', '3', '3', '4', '5', 'rest', 'rest', 'rest'])
    expect(root.dataset.step).toBe('1')
  })

  it('wakes six times per cycle for any number of working marks', () => {
    const { pulse, setTimer } = setup()
    Array.from({ length: 6 }, () => pulse.claim('working'))
    setTimer.mockClear()
    vi.advanceTimersByTime(5000)
    expect(setTimer).toHaveBeenCalledTimes(6)
  })

  it('keeps a single timer for every kind of mark', () => {
    const { pulse, root } = setup()
    pulse.claim('working')
    pulse.claim('waiting')
    pulse.claim('failed')
    pulse.claim('loading')
    expect(vi.getTimerCount()).toBe(1)
    expect(pulse.tracks()).toEqual(['working', 'waiting', 'failed', 'loading'])
    vi.advanceTimersByTime(2900)
    expect(vi.getTimerCount()).toBe(1)
    expect(root.dataset).toEqual({ step: '4', wait: 'erase', fail: 'erase', load: '3' })
  })

  it.each([
    ['waiting', 'wait'],
    ['failed', 'fail']
  ])('draws a %s mark, erases it from where it began, rests grey and starts again', (name, attribute) => {
    const { pulse, root, setTimer } = setup()
    pulse.claim(name)
    expect(root.dataset[attribute]).toBe('draw')
    vi.advanceTimersByTime(2799)
    expect(root.dataset[attribute]).toBe('draw')
    vi.advanceTimersByTime(1)
    expect(root.dataset[attribute]).toBe('erase')
    vi.advanceTimersByTime(1200)
    expect(root.dataset[attribute]).toBeUndefined()
    vi.advanceTimersByTime(1000)
    expect(root.dataset[attribute]).toBe('draw')
    setTimer.mockClear()
    vi.advanceTimersByTime(5000)
    expect(setTimer).toHaveBeenCalledTimes(3)
  })

  it('stops when the window is hidden or motion is reduced, and starts again from its first step', () => {
    const { pulse, root } = setup()
    pulse.claim('working')
    pulse.claim('failed')
    vi.advanceTimersByTime(3100)
    expect(root.dataset).toEqual({ step: '5', fail: 'erase' })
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
    expect(root.dataset).toEqual({ step: '1', fail: 'draw' })
  })

  it('names one attribute per track', () => {
    const attributes = Object.values(TRACKS).map((track) => track.attribute)
    expect(new Set(attributes).size).toBe(attributes.length)
  })
})
