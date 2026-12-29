import { afterEach, describe, expect, it, vi } from 'vitest'
import { readDictationLanguage, spokenLanguage, writeDictationLanguage } from '../../src/shared/dictationLanguage'

function memory(initial) {
  const values = new Map(initial)
  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value)
  }
}

describe('dictation language', () => {
  afterEach(() => vi.restoreAllMocks())

  it('is automatic until one is chosen', () => {
    expect(readDictationLanguage(memory())).toBe('auto')
  })

  it('is read as it was written', () => {
    const storage = memory()
    for (const language of ['fr', 'en', 'auto']) {
      writeDictationLanguage(language, storage)
      expect(storage.getItem('drover.dictation'), language).toBe(language)
      expect(readDictationLanguage(storage), language).toBe(language)
    }
  })

  it('ignores a value it does not know', () => {
    expect(readDictationLanguage(memory([['drover.dictation', 'de']]))).toBe('auto')
  })

  it('is automatic when the storage refuses', () => {
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
    const broken = {
      getItem: () => {
        throw new Error('denied')
      },
      setItem: () => {
        throw new Error('denied')
      }
    }
    expect(readDictationLanguage(broken)).toBe('auto')
    expect(() => writeDictationLanguage('fr', broken)).not.toThrow()
    expect(logged).toHaveBeenCalledTimes(2)
  })

  it("asks for its own language, and for Drover's only when automatic", () => {
    expect(spokenLanguage('auto', 'auto')).toBe('auto')
    expect(spokenLanguage('auto', 'fr')).toBe('fr')
    expect(spokenLanguage('fr', 'en')).toBe('fr')
    expect(spokenLanguage('en', 'auto')).toBe('en')
  })
})
