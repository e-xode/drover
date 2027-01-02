import { describe, expect, it, vi } from 'vitest'
import { hiddenKey, isHidden, readHidden, writeHidden } from '../../src/shared/hidden'

function memory(initial) {
  const values = new Map(initial)
  return { getItem: (key) => values.get(key) ?? null, setItem: (key, value) => values.set(key, value) }
}

describe('hidden sessions of this device', () => {
  it('keeps what was written', () => {
    const storage = memory()
    writeHidden([hiddenKey('m1', 'api'), hiddenKey('m2', 'logs')], storage)
    expect(readHidden(storage)).toEqual(['m1/api', 'm2/logs'])
  })

  it('starts with every session in the column', () => {
    expect(readHidden(memory())).toEqual([])
  })

  it('tells a hidden session by what its machine listed, and by its name', () => {
    const fleet = {
      sessions: {
        m1: [
          { name: 'api', hidden: true },
          { name: 'api-2', hidden: false }
        ],
        m2: [{ name: 'api', hidden: false }]
      }
    }
    expect(isHidden(fleet, 'm1', 'api')).toBe(true)
    expect(isHidden(fleet, 'm2', 'api')).toBe(false)
    expect(isHidden(fleet, 'm1', 'api-2')).toBe(false)
  })

  it('ignores what it cannot use', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    expect(readHidden(memory([['drover.hidden', 'nonsense']]))).toEqual([])
    expect(readHidden(memory([['drover.hidden', '{"m1/api":true}']]))).toEqual([])
    expect(readHidden(memory([['drover.hidden', '["m1/api",3]']]))).toEqual(['m1/api'])
    const broken = {
      getItem: () => {
        throw new Error('denied')
      },
      setItem: () => {
        throw new Error('denied')
      }
    }
    expect(readHidden(broken)).toEqual([])
    expect(() => writeHidden(['m1/api'], broken)).not.toThrow()
    vi.restoreAllMocks()
  })
})
