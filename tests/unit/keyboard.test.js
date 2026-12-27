import { describe, expect, it } from 'vitest'
import { isCopyShortcut, isFocusShortcut, wordEditSequence } from '../../src/shared/keyboard'

describe('keyboard', () => {
  it('turns Ctrl+Backspace into a word erase and leaves Ctrl+Delete to the terminal', () => {
    expect(wordEditSequence({ ctrlKey: true, key: 'Backspace' })).toBe('\x17')
    expect(wordEditSequence({ ctrlKey: true, key: 'Delete' })).toBeNull()
  })

  it('copies with Ctrl+Shift+C and leaves Ctrl+C to the program', () => {
    expect(isCopyShortcut({ ctrlKey: true, shiftKey: true, key: 'C' })).toBe(true)
    expect(isCopyShortcut({ ctrlKey: true, key: 'c' })).toBe(false)
  })

  it('toggles the focus mode with F11 alone', () => {
    expect(isFocusShortcut({ key: 'F11' })).toBe(true)
    expect(isFocusShortcut({ key: 'F11', ctrlKey: true })).toBe(false)
    expect(isFocusShortcut({ key: 'Escape' })).toBe(false)
  })

  it('leaves every other key to the terminal', () => {
    expect(wordEditSequence({ ctrlKey: false, key: 'Backspace' })).toBeNull()
    expect(wordEditSequence({ ctrlKey: true, altKey: true, key: 'Backspace' })).toBeNull()
    expect(wordEditSequence({ ctrlKey: true, key: 'w' })).toBeNull()
  })
})
