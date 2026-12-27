import { describe, expect, it } from 'vitest'
import { compareFingerprint } from '../../src/shared/fingerprint'

const EXPECTED = 'SHA256:ExampleExampleExampleExampleExampleExample0'

describe('compareFingerprint', () => {
  it('tells the same code from another one', () => {
    expect(compareFingerprint(`256 ${EXPECTED} root@dev (ED25519)`, EXPECTED)).toBe('same')
    expect(compareFingerprint('256 SHA256:OtherOtherOther root@dev (ED25519)', EXPECTED)).toBe('different')
    expect(compareFingerprint(EXPECTED.slice(0, -1), EXPECTED)).toBe('different')
  })

  it('finds the code among several lines', () => {
    expect(compareFingerprint(`3072 SHA256:OtherOtherOther (RSA)\n256 ${EXPECTED} (ED25519)`, EXPECTED)).toBe('same')
  })

  it('says when there is nothing to compare', () => {
    expect(compareFingerprint('   ', EXPECTED)).toBe('empty')
    expect(compareFingerprint('ssh-ed25519 AAAA', EXPECTED)).toBe('unreadable')
  })
})
