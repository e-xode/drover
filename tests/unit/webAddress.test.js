import { describe, expect, it } from 'vitest'
import { MAX_ADDRESS, linkTo, webAddress } from '../../src/shared/webAddress'

describe('an address a program printed', () => {
  it('is opened as its normalized form, with a punycode host', () => {
    expect(webAddress('https://example.test/a?b=1#c')).toEqual({ address: 'https://example.test/a?b=1#c', host: 'example.test' })
    expect(webAddress('http://example.test:8080/x')).toMatchObject({ host: 'example.test:8080' })
    expect(webAddress('https://bücher.example.test/')).toEqual({ address: 'https://xn--bcher-kva.example.test/', host: 'xn--bcher-kva.example.test' })
  })

  it('is refused outside http and https', () => {
    for (const address of ['file:///etc/passwd', 'javascript:alert(1)', 'mailto:a@example.test', 'ssh://example.test', 'data:text/html,x', 'intent://example.test', 'https:/example.test', 'example.test', '', 'https://']) {
      expect(webAddress(address)).toBeNull()
    }
  })

  it('is refused with control, bidirectional or invisible characters', () => {
    for (const character of ['\x00', '\x1b', '\n', '\t', ' ', '\u00a0', '\u202e', '\u2066', '\u200b', '\u200d', '\ufeff', '\u00ad', '\u3164', '\ufe0f', '\u2800', '\u2028']) {
      expect(webAddress(`https://example.test/a${character}b`)).toBeNull()
    }
  })

  it('is refused with a user name, a password or an excessive length', () => {
    expect(webAddress('https://example.test@evil.example.test/')).toBeNull()
    expect(webAddress('https://user:secret@example.test/')).toBeNull()
    expect(webAddress(`https://example.test/${'a'.repeat(MAX_ADDRESS)}`)).toBeNull()
    expect(webAddress(`https://example.test/${'é'.repeat(MAX_ADDRESS / 3)}`)).toBeNull()
  })
})

describe('whether the address is shown before it is opened', () => {
  it('opens directly only what the screen shows', () => {
    expect(linkTo('https://example.test/page', 'https://example.test/page').direct).toBe(true)
    expect(linkTo('https://example.test', 'https://example.test').direct).toBe(true)
  })

  it('asks for a hidden target, joined rows or a punycode host', () => {
    expect(linkTo('https://evil.example.test/', 'https://good.example.test/').direct).toBe(false)
    expect(linkTo('https://example.test/', 'the documentation').direct).toBe(false)
    expect(linkTo('https://example.test/page', null).direct).toBe(false)
    expect(linkTo('https://bücher.example.test', 'https://bücher.example.test').direct).toBe(false)
    expect(linkTo('https://example.test/a/../b', 'https://example.test/a/../b').direct).toBe(false)
  })

  it('offers the row alone only beside another address that is asked about', () => {
    expect(linkTo('https://example.test/pageDone', null, 'https://example.test/page').alone).toBe('https://example.test/page')
    expect(linkTo('https://example.test/pageDone', null, 'https://bücher.example.test/').alone).toBe('https://xn--bcher-kva.example.test/')
    expect(linkTo('https://example.test/page', null, 'https://example.test/page').alone).toBeNull()
    expect(linkTo('https://example.test/page', null, 'https://').alone).toBeNull()
    expect(linkTo('https://example.test/page', null, 'https://a@example.test/').alone).toBeNull()
    expect(linkTo('https://example.test/page', null).alone).toBeNull()
    expect(linkTo('https://example.test/page', 'https://example.test/page', 'https://example.test/pa').alone).toBeNull()
  })

  it('offers nothing for what is refused', () => {
    expect(linkTo('file:///etc/passwd', 'file:///etc/passwd')).toBeNull()
  })
})
