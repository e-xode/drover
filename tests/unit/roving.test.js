import { describe, expect, it } from 'vitest'
import { neighbour } from '../../src/shared/roving'

const NAMES = ['general', 'appearance', 'keyboard']

describe('arrow keys in a list of choices', () => {
  it('goes to the next and the previous one', () => {
    expect(neighbour(NAMES, 'general', 'ArrowDown')).toBe('appearance')
    expect(neighbour(NAMES, 'appearance', 'ArrowUp')).toBe('general')
    expect(neighbour(NAMES, 'general', 'ArrowRight')).toBe('appearance')
    expect(neighbour(NAMES, 'appearance', 'ArrowLeft')).toBe('general')
  })

  it('wraps at both ends', () => {
    expect(neighbour(NAMES, 'keyboard', 'ArrowDown')).toBe('general')
    expect(neighbour(NAMES, 'general', 'ArrowUp')).toBe('keyboard')
  })

  it('goes to the first and the last one', () => {
    expect(neighbour(NAMES, 'keyboard', 'Home')).toBe('general')
    expect(neighbour(NAMES, 'general', 'End')).toBe('keyboard')
  })

  it('leaves every other key alone', () => {
    expect(neighbour(NAMES, 'general', 'Tab')).toBe(null)
    expect(neighbour(NAMES, 'general', 'a')).toBe(null)
    expect(neighbour(NAMES, 'general', 'Escape')).toBe(null)
  })

  it('keeps up and down for the page when the list is flat', () => {
    expect(neighbour(NAMES, 'general', 'ArrowDown', { flat: true })).toBe(null)
    expect(neighbour(NAMES, 'general', 'ArrowUp', { flat: true })).toBe(null)
    expect(neighbour(NAMES, 'general', 'ArrowRight', { flat: true })).toBe('appearance')
  })
})
