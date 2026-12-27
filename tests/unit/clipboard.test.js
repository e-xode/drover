import { describe, expect, it } from 'vitest'
import { isPasteShortcut, pastedImage } from '../../src/shared/clipboard'

function clipboard(text, types) {
  return {
    getData: () => text,
    items: types.map((type) => ({ kind: type.startsWith('image/') ? 'file' : 'string', type, getAsFile: () => type }))
  }
}

describe('clipboard', () => {
  it('takes an image only when there is no text to paste', () => {
    expect(pastedImage(clipboard('', ['text/html', 'image/png']))).toBe('image/png')
    expect(pastedImage(clipboard('hello', ['image/png']))).toBeNull()
    expect(pastedImage(clipboard('', []))).toBeNull()
    expect(pastedImage(null)).toBeNull()
  })

  it('leaves Ctrl+V to the system so the paste event fires', () => {
    expect(isPasteShortcut({ ctrlKey: true, key: 'v' })).toBe(true)
    expect(isPasteShortcut({ ctrlKey: true, shiftKey: true, key: 'V' })).toBe(true)
    expect(isPasteShortcut({ ctrlKey: true, altKey: true, key: 'v' })).toBe(false)
    expect(isPasteShortcut({ ctrlKey: false, key: 'v' })).toBe(false)
  })
})
