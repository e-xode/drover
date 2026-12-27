import { describe, expect, it } from 'vitest'
import { inOrder, moved } from '../../src/shared/order'

const ids = ['a', 'b', 'c']

describe('order', () => {
  it('moves an item up or down, before or after its target', () => {
    expect(moved(ids, 'c', 'a', false)).toEqual(['c', 'a', 'b'])
    expect(moved(ids, 'a', 'c', true)).toEqual(['b', 'c', 'a'])
    expect(moved(ids, 'a', 'b', true)).toEqual(['b', 'a', 'c'])
  })

  it('reports nothing when the order stays or an item is gone', () => {
    expect(moved(ids, 'a', 'a', true)).toBeNull()
    expect(moved(ids, 'a', 'b', false)).toBeNull()
    expect(moved(ids, 'x', 'b', false)).toBeNull()
    expect(moved(ids, 'a', 'x', false)).toBeNull()
  })

  it('keeps items it does not know after the listed ones', () => {
    const items = [{ name: 'a' }, { name: 'b' }, { name: 'c' }, { name: 'd' }]
    expect(inOrder(items, ['c', 'gone', 'a'], 'name').map((item) => item.name)).toEqual(['c', 'a', 'b', 'd'])
  })
})
