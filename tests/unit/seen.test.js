import { describe, expect, it, vi } from 'vitest'
import { readSeen, seenKey, writeSeen } from '../../src/shared/seen'

function memory(initial) {
  const values = new Map(initial)
  return { getItem: (key) => values.get(key) ?? null, setItem: (key, value) => values.set(key, value) }
}

describe('finished tabs already seen', () => {
  it('keeps what was written', () => {
    const storage = memory()
    writeSeen({ [seenKey('m1', 'drv_api_claude_1')]: 12 }, storage)
    expect(readSeen(storage)).toEqual({ 'm1/drv_api_claude_1': 12 })
  })

  it('starts empty, with or without a storage', () => {
    expect(readSeen(memory())).toEqual({})
    expect(readSeen()).toEqual({})
    expect(() => writeSeen({ a: 1 })).not.toThrow()
  })

  it('ignores what it cannot use', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    expect(readSeen(memory([['drover.seen', 'nonsense']]))).toEqual({})
    expect(readSeen(memory([['drover.seen', '["m1"]']]))).toEqual({})
    expect(readSeen(memory([['drover.seen', 'null']]))).toEqual({})
    const broken = {
      getItem: () => {
        throw new Error('denied')
      },
      setItem: () => {
        throw new Error('denied')
      }
    }
    expect(readSeen(broken)).toEqual({})
    expect(() => writeSeen({ a: 1 }, broken)).not.toThrow()
    vi.restoreAllMocks()
  })
})
