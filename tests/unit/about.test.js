import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { PROJECT_LINKS, PUBLISHER_LINK, VERSION, addressOf } from '../../src/shared/about'

const capability = JSON.parse(readFileSync(new URL('../../src-tauri/capabilities/default.json', import.meta.url), 'utf8'))
const packageVersion = JSON.parse(readFileSync(new URL('../../package.json', import.meta.url), 'utf8')).version
const opener = capability.permissions.filter((permission) => typeof permission === 'object')
const patterns = opener.flatMap((permission) => permission.allow.map((entry) => entry.url))
const LINKS = [...PROJECT_LINKS, PUBLISHER_LINK].map((link) => link.name)
const LOCALES = ['en', 'fr']

function allows(pattern, address) {
  const escaped = pattern.replace(/[.*+?^${}()|\\/]/g, '\\$&')
  return new RegExp(`^${escaped}$`).test(address)
}

function allowed(address) {
  return patterns.some((pattern) => allows(pattern, address))
}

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

  it('has no wildcard and only https addresses of the two sites', () => {
    for (const pattern of patterns) {
      expect(pattern).not.toMatch(/[*?{}!]/)
      expect(pattern).toMatch(/^https:\/\/(github\.com\/e-xode\/drover|www\.e-xode\.net\/)/)
      expect(pattern.replaceAll('[0-9]', '')).not.toMatch(/[[\]]/)
    }
  })

  it('allows every link of the page, in both languages', () => {
    for (const locale of LOCALES) {
      for (const name of LINKS) {
        expect(allowed(addressOf(name, locale))).toBe(true)
      }
    }
  })

  it('allows the release notes of versions to come', () => {
    for (const release of ['0.9.9', '0.16.0', '0.16.12', '1.0.0', '1.2.34']) {
      expect(allowed(addressOf('notes', 'en', release))).toBe(true)
    }
  })

  it('allows every pattern to be reached by a link, and nothing else', () => {
    const reachable = ['0.0.0', '0.0.10', '0.10.0', '0.10.10'].map((release) => addressOf('notes', 'en', release))
    const every = [...LOCALES.flatMap((locale) => LINKS.map((name) => addressOf(name, locale))), ...reachable]
    expect(patterns.filter((pattern) => !every.some((address) => allows(pattern, address)))).toEqual([])
  })

  it('refuses any other address', () => {
    const refused = [
      'http://github.com/e-xode/drover',
      'https://github.com/e-xode/drover/',
      'https://github.com/e-xode/drover/issues',
      'https://github.com/e-xode/drover.evil',
      'https://github.com/e-xode/drover/releases/tag/v0.16.0/../../../../other',
      'https://github.com/e-xode/drover/releases/tag/v0.16.x',
      'https://github.com/e-xode/drover/releases/tag/v0a16b0',
      'https://www.e-xode.net/',
      'https://www.e-xode.net/fr/produits/drover?x=1',
      'https://example.test/',
      'file:///etc/passwd'
    ]
    expect(refused.filter(allowed)).toEqual([])
  })
})
