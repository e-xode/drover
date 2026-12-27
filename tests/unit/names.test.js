import { describe, expect, it } from 'vitest'
import { isValidSessionName, selectionKey, suggestSessionName, tabLabel } from '../../src/shared/names'

describe('session names', () => {
  it('accepts what the machine side accepts', () => {
    expect(isValidSessionName('api-2')).toBe(true)
    expect(isValidSessionName('9lives')).toBe(true)
  })

  it('rejects separators, capitals and shell characters', () => {
    for (const bad of ['', '-api', 'Api', 'a_b', 'a b', 'a;b', "a'b", 'a'.repeat(33)]) {
      expect(isValidSessionName(bad)).toBe(false)
    }
  })

  it('turns free text into a valid name', () => {
    expect(suggestSessionName('  Mon Projet Été_2 ')).toBe('mon-projet-ete-2')
    expect(isValidSessionName(suggestSessionName('Web Front!'))).toBe(true)
  })

  it('labels tabs and selections', () => {
    expect(tabLabel({ index: 3 }, 'Claude')).toBe('Claude 3')
    expect(selectionKey('m1', 'api')).toBe('m1/api')
  })
})
