import { describe, expect, it } from 'vitest'
import { base64Codec, base64ToBytes, bytesToBase64, controlByte, textToBytes } from '../../src/shared/bytes'

describe('terminal bytes', () => {
  it('round-trips binary data through base64', () => {
    const bytes = new Uint8Array(70000).map((_, index) => index % 256)
    expect(base64ToBytes(bytesToBase64(bytes))).toEqual(bytes)
  })

  it('decodes the same bytes with or without the native functions', () => {
    const bytes = new Uint8Array(70000).map((_, index) => (index * 7) % 256)
    const byHand = base64Codec({ prototype: {} })
    const text = byHand.encode(bytes)
    expect(text).toBe(Buffer.from(bytes).toString('base64'))
    expect(byHand.decode(text)).toEqual(bytes)
    expect(base64ToBytes(text)).toEqual(bytes)
    expect(bytesToBase64(bytes)).toBe(text)
  })

  it('uses the native functions when the engine has them', () => {
    const calls = []
    const native = {
      prototype: { toBase64: () => {} },
      fromBase64(text) {
        calls.push(text)
        return new Uint8Array([1])
      }
    }
    expect(base64Codec(native).decode('AQ==')).toEqual(new Uint8Array([1]))
    expect(calls).toEqual(['AQ=='])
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
