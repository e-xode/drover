import { describe, expect, it } from 'vitest'
import en from '../../src/i18n/en.json'
import fr from '../../src/i18n/fr.json'
import { resolveLocale } from '../../src/i18n'
import { KNOWN } from '../../src/shared/errors'

function keys(node, prefix = '') {
  return Object.entries(node).flatMap(([key, value]) =>
    typeof value === 'object' ? keys(value, `${prefix}${key}.`) : [`${prefix}${key}`]
  )
}

describe('translations', () => {
  it('has the same keys in English and French', () => {
    expect(keys(fr).sort()).toEqual(keys(en).sort())
  })

  it('has a text for every error code', () => {
    expect([...KNOWN].filter((code) => !en.errors[code])).toEqual([])
  })

  it('follows the configured language, then the system one', () => {
    expect(resolveLocale('fr', 'en-US')).toBe('fr')
    expect(resolveLocale('auto', 'fr-FR')).toBe('fr')
    expect(resolveLocale('auto', 'de-DE')).toBe('en')
  })
})
