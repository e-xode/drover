import { describe, expect, it } from 'vitest'
import { base64ToBytes, bytesToBase64, controlByte, textToBytes } from '../../src/shared/bytes'

describe('terminal bytes', () => {
  it('round-trips binary data through base64', () => {
    const bytes = new Uint8Array(70000).map((_, index) => index % 256)
    expect(base64ToBytes(bytesToBase64(bytes))).toEqual(bytes)
  })

  it('encodes text as UTF-8', () => {
    expect(Array.from(textToBytes('é'))).toEqual([0xc3, 0xa9])
  })

  it('maps letters to control codes only', () => {
    expect(controlByte('c')).toBe('\x03')
    expect(controlByte('D')).toBe('\x04')
    expect(controlByte('1')).toBeNull()
    expect(controlByte('ab')).toBeNull()
  })
})
