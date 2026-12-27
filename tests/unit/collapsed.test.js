import { describe, expect, it, vi } from 'vitest'
import { readCollapsed, writeCollapsed } from '../../src/shared/collapsed'

function memory(initial) {
  const values = new Map(initial)
  return { getItem: (key) => values.get(key) ?? null, setItem: (key, value) => values.set(key, value) }
}

describe('collapsed machines', () => {
  it('keeps what was written', () => {
    const storage = memory()
    writeCollapsed(['m1', 'm2'], storage)
    expect(readCollapsed(storage)).toEqual(['m1', 'm2'])
  })

  it('starts with every machine open', () => {
    expect(readCollapsed(memory())).toEqual([])
  })

  it('ignores what it cannot use', () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    expect(readCollapsed(memory([['drover.collapsed', 'nonsense']]))).toEqual([])
    expect(readCollapsed(memory([['drover.collapsed', '{"m1":true}']]))).toEqual([])
    expect(readCollapsed(memory([['drover.collapsed', '["m1",3]']]))).toEqual(['m1'])
    const broken = {
      getItem: () => {
        throw new Error('denied')
      },
      setItem: () => {
        throw new Error('denied')
      }
    }
    expect(readCollapsed(broken)).toEqual([])
    expect(() => writeCollapsed(['m1'], broken)).not.toThrow()
    vi.restoreAllMocks()
  })
})
