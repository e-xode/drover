import { describe, expect, it } from 'vitest'
import { isKeySelectionComplete, isLastUseOfKey } from '../../src/shared/keys'

const machine = (id, key) => ({ id, key })

describe('isLastUseOfKey', () => {
  it('is true only when the machine has a key of its own that no other machine uses', () => {
    const alone = machine('a', 'work')
    expect(isLastUseOfKey([alone, machine('b', 'other')], alone)).toBe(true)
    expect(isLastUseOfKey([alone, machine('b', 'work')], alone)).toBe(false)
    expect(isLastUseOfKey([machine('c', '')], machine('c', ''))).toBe(false)
  })
})

describe('a key named by the configuration but absent here', () => {
  it('waits for an explicit choice', () => {
    expect(isKeySelectionComplete({ choice: 'id_work', path: '', missing: true })).toBe(false)
    expect(isKeySelectionComplete({ choice: 'id_work', path: '' })).toBe(true)
  })
})
