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
  it('is not skipped until it is written', () => {
    const storage = memory()
    expect(readKeySkipped(storage)).toBe('')
    writeKeySkipped('missing', storage)
    expect(readKeySkipped(storage)).toBe('missing')
    writeKeySkipped('unreadable', storage)
    expect(readKeySkipped(storage)).toBe('unreadable')
    expect(storage.getItem('drover.keySkipped')).toBe('unreadable')
  })

  it('reads the skip of an earlier version as one of a missing key', () => {
    expect(readKeySkipped(memory([['drover.keySkipped', '1']]))).toBe('missing')
  })

  it('remembers no skip of a key that exists', () => {
    for (const state of ['locked', 'ready', true]) {
      const storage = memory([['drover.keySkipped', 'missing']])
      writeKeySkipped(state, storage)
      expect(storage.getItem('drover.keySkipped')).toBeNull()
    }
    expect(readKeySkipped(memory([['drover.keySkipped', 'locked']]))).toBe('')
  })

  it('forgets the skip', () => {
    const storage = memory([['drover.keySkipped', '1']])
    writeKeySkipped('', storage)
    expect(readKeySkipped(storage)).toBe('')
    expect(storage.getItem('drover.keySkipped')).toBeNull()
  })

  it('ignores what it cannot use', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    expect(readKeySkipped(memory([['drover.keySkipped', 'true']]))).toBe('')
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
    expect(readKeySkipped(broken)).toBe('')
    expect(() => writeKeySkipped('missing', broken)).not.toThrow()
    expect(() => writeKeySkipped('', broken)).not.toThrow()
    vi.restoreAllMocks()
  })
})
