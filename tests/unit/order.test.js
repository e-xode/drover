import { describe, expect, it } from 'vitest'
import { inOrder, woven } from '../../src/shared/order'

describe('order', () => {
  it('reorders the shown items and leaves the others where they are', () => {
    expect(woven(['a', 'aside', 'b', 'c'], ['c', 'a', 'b'])).toEqual(['c', 'aside', 'a', 'b'])
    expect(woven(['a', 'b'], [])).toEqual(['a', 'b'])
  })

  it('keeps items it does not know after the listed ones', () => {
    const items = [{ name: 'a' }, { name: 'b' }, { name: 'c' }, { name: 'd' }]
    expect(inOrder(items, ['c', 'gone', 'a'], 'name').map((item) => item.name)).toEqual(['c', 'a', 'b', 'd'])
  })
})
