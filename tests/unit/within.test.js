import { describe, expect, it, vi } from 'vitest'
import { within } from '../../src/shared/within'
import { isOneCharacter } from '../../src/shared/bytes'

describe('an answer that must come in time', () => {
  it('gives the answer, or the fallback once late, and leaves no timer', async () => {
    vi.useFakeTimers()
    await expect(within(Promise.resolve(false), 3000, true)).resolves.toBe(false)
    const late = within(new Promise(() => {}), 3000, true)
    await vi.advanceTimersByTimeAsync(3000)
    await expect(late).resolves.toBe(true)
    expect(vi.getTimerCount()).toBe(0)
    vi.useRealTimers()
  })
})

describe('what an armed Ctrl drops', () => {
  it('is one printable character, not Enter, a word or a paste', () => {
    expect(['1', 'é', ' ', '?'].every(isOneCharacter)).toBe(true)
    expect(['\r', '\x7f', '\t', 'word', 'two\nlines'].some(isOneCharacter)).toBe(false)
  })
})
