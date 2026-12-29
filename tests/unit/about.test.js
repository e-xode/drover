import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { PROJECT_LINKS, PUBLISHER_LINK, VERSION, addressOf } from '../../src/shared/about'

const capability = JSON.parse(readFileSync(new URL('../../src-tauri/capabilities/default.json', import.meta.url), 'utf8'))
const packageVersion = JSON.parse(readFileSync(new URL('../../package.json', import.meta.url), 'utf8')).version
const opener = capability.permissions.filter((permission) => typeof permission === 'object')
const LINKS = [...PROJECT_LINKS, PUBLISHER_LINK].map((link) => link.name)
const LOCALES = ['en', 'fr']

describe('the links of the About page', () => {
  it('shows the version of the package', () => {
    expect(VERSION).toBe(packageVersion)
  })

  it('leads to GitHub and to the page of the publisher in the language of the interface', () => {
    expect(addressOf('source', 'en')).toBe('https://github.com/e-xode/drover')
    expect(addressOf('contribute', 'fr')).toBe('https://github.com/e-xode/drover/blob/main/CONTRIBUTING.md')
    expect(addressOf('notes', 'en', '0.16.0')).toBe('https://github.com/e-xode/drover/releases/tag/v0.16.0')
    expect(addressOf('publisher', 'fr')).toBe('https://www.e-xode.net/fr/produits/drover')
    expect(addressOf('publisher', 'en')).toBe('https://www.e-xode.net/en/products/drover')
    expect(addressOf('publisher', 'de')).toBe('https://www.e-xode.net/en/products/drover')
  })

  it('carries no parameter', () => {
    for (const name of LINKS) {
      expect(addressOf(name, 'fr')).not.toMatch(/[?#&=]/)
    }
  })
})

describe('what the interface may ask the system to open', () => {
  it('is the opening of an address and nothing else of the opener', () => {
    expect(capability.permissions.filter((permission) => typeof permission === 'string')).toEqual(['core:default'])
    expect(opener.map((permission) => permission.identifier)).toEqual(['opener:allow-open-url'])
    expect(opener.every((permission) => !permission.deny)).toBe(true)
  })

  it('gives an address and nothing else in each entry', () => {
    const entries = opener.flatMap((permission) => permission.allow)
    expect(entries.length).toBeGreaterThan(0)
    for (const entry of entries) {
      expect(Object.keys(entry)).toEqual(['url'])
    }
    expect(opener.every((permission) => Object.keys(permission).sort().join() === 'allow,identifier')).toBe(true)
  })

  it('is any http or https address and no other scheme, exactly', () => {
    expect(opener.flatMap((permission) => permission.allow)).toEqual([{ url: 'https://*' }, { url: 'http://*' }])
  })

  it('allows every link of the page, in both languages, on the two sites only', () => {
    for (const locale of LOCALES) {
      for (const name of LINKS) {
        expect(addressOf(name, locale)).toMatch(/^https:\/\/(github\.com\/e-xode\/drover|www\.e-xode\.net\/)/)
      }
    }
  })
})
