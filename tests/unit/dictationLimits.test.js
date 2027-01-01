import { afterEach, describe, expect, it, vi } from 'vitest'
import { DEFAULT_LIMITS, FREE_SILENCES, LENGTHS, SILENCES, readDictationLimits, secondsShown, writeDictationLimits } from '../../src/shared/dictationLimits'

function memory(initial) {
  const values = new Map(initial)
  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value)
  }
}

describe('the limits of a dictation', () => {
  afterEach(() => vi.restoreAllMocks())

  it('are six seconds of silence and five minutes until others are chosen', () => {
    expect(DEFAULT_LIMITS).toEqual({ silence: 6, longest: 300, free: 1500 })
    expect(readDictationLimits(memory())).toEqual(DEFAULT_LIMITS)
    expect([SILENCES, LENGTHS]).toEqual([[3, 6, 10], [120, 300, 600]])
  })

  it('send a sentence of free listening after one and a half seconds, or one of four silences', () => {
    expect(FREE_SILENCES).toEqual([1000, 1500, 2000, 3000])
    for (const free of FREE_SILENCES) {
      const storage = memory()
      writeDictationLimits({ ...DEFAULT_LIMITS, free }, storage)
      expect(readDictationLimits(storage).free).toBe(free)
    }
  })

  it('write a silence in seconds as the language does', () => {
    expect([secondsShown(1500, 'en'), secondsShown(1500, 'fr'), secondsShown(3000, 'fr')]).toEqual(['1.5', '1,5', '3'])
  })

  it('are read as they were written', () => {
    const storage = memory()
    writeDictationLimits({ silence: 10, longest: 120, free: 3000 }, storage)
    expect(readDictationLimits(storage)).toEqual({ silence: 10, longest: 120, free: 3000 })
  })

  it.each([
    ['{"silence":4,"longest":9000}', DEFAULT_LIMITS],
    ['{"silence":"3","longest":600}', { silence: 6, longest: 600, free: 1500 }],
    ['{"silence":3,"longest":600,"free":1200}', { silence: 3, longest: 600, free: 1500 }],
    ['{"free":"2000"}', DEFAULT_LIMITS],
    ['null', DEFAULT_LIMITS],
    ['nonsense', DEFAULT_LIMITS]
  ])('take the usual value where %s is kept', (kept, wanted) => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    expect(readDictationLimits(memory([['drover.dictationLimits', kept]]))).toEqual(wanted)
  })
})
