import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createAloud, REOPEN_MS } from '../../src/shared/aloud'

describe('what is sounding', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it('lasts until a moment after the last voice ended', () => {
    const aloud = createAloud()
    const first = aloud.hold()
    const second = aloud.hold()
    first()
    first()
    vi.advanceTimersByTime(REOPEN_MS * 2)
    expect(aloud.sounding.value).toBe(true)
    second()
    vi.advanceTimersByTime(REOPEN_MS - 1)
    expect(aloud.sounding.value).toBe(true)
    vi.advanceTimersByTime(1)
    expect(aloud.sounding.value).toBe(false)
  })

  it('starts again when a voice follows before the end of the moment', () => {
    const aloud = createAloud()
    aloud.hold()()
    vi.advanceTimersByTime(REOPEN_MS - 1)
    const release = aloud.hold()
    vi.advanceTimersByTime(REOPEN_MS * 2)
    expect(aloud.sounding.value).toBe(true)
    release()
    vi.advanceTimersByTime(REOPEN_MS)
    expect(aloud.sounding.value).toBe(false)
  })
})
