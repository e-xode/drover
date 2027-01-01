import { afterEach, describe, expect, it, vi } from 'vitest'
import { DEFAULT_LIMITS, LENGTHS, SILENCES, readDictationLimits, writeDictationLimits } from '../../src/shared/dictationLimits'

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
    expect(DEFAULT_LIMITS).toEqual({ silence: 6, longest: 300 })
    expect(readDictationLimits(memory())).toEqual(DEFAULT_LIMITS)
    expect([SILENCES, LENGTHS]).toEqual([[3, 6, 10], [120, 300, 600]])
  })

  it('are read as they were written', () => {
    const storage = memory()
    writeDictationLimits({ silence: 10, longest: 120 }, storage)
    expect(readDictationLimits(storage)).toEqual({ silence: 10, longest: 120 })
  })

  it.each([
    ['{"silence":4,"longest":9000}', DEFAULT_LIMITS],
    ['{"silence":"3","longest":600}', { silence: 6, longest: 600 }],
    ['null', DEFAULT_LIMITS],
    ['nonsense', DEFAULT_LIMITS]
  ])('take the usual value where %s is kept', (kept, wanted) => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    expect(readDictationLimits(memory([['drover.dictationLimits', kept]]))).toEqual(wanted)
  })
})
