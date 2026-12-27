import { describe, expect, it } from 'vitest'
import { isLastUseOfKey } from '../../src/shared/keys'

const machine = (id, key) => ({ id, key })

describe('isLastUseOfKey', () => {
  it('is true only when the machine has a key of its own that no other machine uses', () => {
    const alone = machine('a', 'work')
    expect(isLastUseOfKey([alone, machine('b', 'other')], alone)).toBe(true)
    expect(isLastUseOfKey([alone, machine('b', 'work')], alone)).toBe(false)
    expect(isLastUseOfKey([machine('c', '')], machine('c', ''))).toBe(false)
  })
})
