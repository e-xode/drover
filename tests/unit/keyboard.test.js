import { describe, expect, it, vi } from 'vitest'
import { isCopyShortcut, isFindShortcut, isFullscreenShortcut, keepFindBarClosed, moveStep, wordEditSequence } from '../../src/shared/keyboard'

describe('keyboard', () => {
  it('moves one place with Alt and the arrows of the list, and nothing else', () => {
    const alt = (key, more) => ({ key, altKey: true, ...more })
    expect(moveStep(alt('ArrowLeft'))).toBe(-1)
    expect(moveStep(alt('ArrowRight'))).toBe(1)
    expect(moveStep(alt('ArrowUp'))).toBe(0)
    expect(moveStep(alt('ArrowUp'), 'y')).toBe(-1)
    expect(moveStep(alt('ArrowDown'), 'y')).toBe(1)
    expect(moveStep(alt('ArrowLeft'), 'y')).toBe(0)
    expect(moveStep(alt('ArrowDown', { shiftKey: true }), 'y')).toBe(0)
    expect(moveStep({ key: 'ArrowDown' }, 'y')).toBe(0)
  })

  it('turns Ctrl+Backspace into a word erase and leaves Ctrl+Delete to the terminal', () => {
    expect(wordEditSequence({ ctrlKey: true, key: 'Backspace' })).toBe('\x17')
    expect(wordEditSequence({ ctrlKey: true, key: 'Delete' })).toBeNull()
  })

  it('copies with Ctrl+Shift+C and leaves Ctrl+C to the program', () => {
    expect(isCopyShortcut({ ctrlKey: true, shiftKey: true, key: 'C' })).toBe(true)
    expect(isCopyShortcut({ ctrlKey: true, key: 'c' })).toBe(false)
  })

  it('toggles full screen with F11 alone', () => {
    expect(isFullscreenShortcut({ key: 'F11' })).toBe(true)
    expect(isFullscreenShortcut({ key: 'F11', ctrlKey: true })).toBe(false)
    expect(isFullscreenShortcut({ key: 'Escape' })).toBe(false)
  })

  it('knows the keys that open the find bar of the webview', () => {
    for (const event of [
      { key: 'f', ctrlKey: true },
      { key: 'F', ctrlKey: true, shiftKey: true },
      { key: 'g', ctrlKey: true },
      { key: 'G', ctrlKey: true, shiftKey: true },
      { key: 'F3' },
      { key: 'F3', shiftKey: true }
    ]) {
      expect(isFindShortcut(event)).toBe(true)
    }
    for (const event of [{ key: 'f' }, { key: 'f', ctrlKey: true, altKey: true }, { key: 'h', ctrlKey: true }, { key: 'F4' }, { key: 'Enter' }]) {
      expect(isFindShortcut(event)).toBe(false)
    }
  })

  it('keeps the find bar closed without taking the key from the terminal', () => {
    const find = { key: 'f', ctrlKey: true, preventDefault: vi.fn(), stopPropagation: vi.fn(), stopImmediatePropagation: vi.fn() }
    keepFindBarClosed(find)
    expect(find.preventDefault).toHaveBeenCalledOnce()
    expect(find.stopPropagation).not.toHaveBeenCalled()
    expect(find.stopImmediatePropagation).not.toHaveBeenCalled()
    const other = { key: 'c', ctrlKey: true, preventDefault: vi.fn() }
    keepFindBarClosed(other)
    expect(other.preventDefault).not.toHaveBeenCalled()
  })

  it('leaves every other key to the terminal', () => {
    expect(wordEditSequence({ ctrlKey: false, key: 'Backspace' })).toBeNull()
    expect(wordEditSequence({ ctrlKey: true, altKey: true, key: 'Backspace' })).toBeNull()
    expect(wordEditSequence({ ctrlKey: true, key: 'w' })).toBeNull()
  })
})
