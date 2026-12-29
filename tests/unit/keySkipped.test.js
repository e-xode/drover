import { describe, expect, it, vi } from 'vitest'
import { readKeySkipped, writeKeySkipped } from '../../src/shared/keySkipped'

function memory(initial) {
  const values = new Map(initial)
  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value),
    removeItem: (key) => values.delete(key)
  }
}

describe('skipped key step', () => {
  it('is not skipped until the choice is written', () => {
    const storage = memory()
    expect(readKeySkipped(storage)).toBe(false)
    writeKeySkipped(true, storage)
    expect(readKeySkipped(storage)).toBe(true)
    expect(storage.getItem('drover.keySkipped')).toBe('1')
  })

  it('reads the choice made in any earlier version', () => {
    for (const stored of ['1', 'missing', 'unreadable']) {
      expect(readKeySkipped(memory([['drover.keySkipped', stored]])), stored).toBe(true)
    }
    expect(readKeySkipped(memory([['drover.keySkipped', 'locked']]))).toBe(false)
  })

  it('forgets the choice', () => {
    const storage = memory([['drover.keySkipped', '1']])
    writeKeySkipped(false, storage)
    expect(readKeySkipped(storage)).toBe(false)
    expect(storage.getItem('drover.keySkipped')).toBeNull()
  })

  it('ignores what it cannot use', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    expect(readKeySkipped(memory([['drover.keySkipped', 'true']]))).toBe(false)
    const broken = {
      getItem: () => {
        throw new Error('denied')
      },
      setItem: () => {
        throw new Error('denied')
      },
      removeItem: () => {
        throw new Error('denied')
      }
    }
    expect(readKeySkipped(broken)).toBe(false)
    expect(() => writeKeySkipped(true, broken)).not.toThrow()
    expect(() => writeKeySkipped(false, broken)).not.toThrow()
    vi.restoreAllMocks()
  })
})
