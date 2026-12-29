import { describe, expect, it } from 'vitest'
import en from '../../src/i18n/en.json'
import { isPasteShortcut } from '../../src/shared/clipboard'
import { isCopyShortcut, isFullscreenShortcut, moveStep, wordEditSequence } from '../../src/shared/keyboard'
import { NAMED_KEYS, SHORTCUTS, shortcutsFor } from '../../src/shared/shortcuts'

const none = { ctrlKey: false, altKey: false, metaKey: false, shiftKey: false }

describe('the shortcuts listed in the settings', () => {
  it('are the ones the code answers to', () => {
    const answers = {
      fullscreen: isFullscreenShortcut({ ...none, key: 'F11' }),
      copy: isCopyShortcut({ ...none, key: 'C', ctrlKey: true, shiftKey: true }),
      paste: isPasteShortcut({ ...none, key: 'v', ctrlKey: true }) && isPasteShortcut({ ...none, key: 'V', ctrlKey: true, shiftKey: true }),
      eraseWord: Boolean(wordEditSequence({ ...none, key: 'Backspace', ctrlKey: true })),
      moveTab: moveStep({ ...none, key: 'ArrowLeft', altKey: true }) === -1 && moveStep({ ...none, key: 'ArrowRight', altKey: true }) === 1
    }
    expect(answers).toEqual({ fullscreen: true, copy: true, paste: true, eraseWord: true, moveTab: true })
    expect(SHORTCUTS.map((shortcut) => shortcut.name)).toEqual(['fullscreen', 'copy', 'paste', 'eraseWord', 'moveTab', 'escape', 'enter'])
    expect(SHORTCUTS.find((shortcut) => shortcut.name === 'copy').combos).toEqual([['ctrl', 'shift', 'C']])
    expect(SHORTCUTS.find((shortcut) => shortcut.name === 'paste').combos).toEqual([
      ['ctrl', 'V'],
      ['ctrl', 'shift', 'V']
    ])
    expect(isCopyShortcut({ ...none, key: 'c', ctrlKey: true })).toBe(false)
    expect(moveStep({ ...none, key: 'ArrowLeft' })).toBe(0)
    expect(moveStep({ ...none, key: 'ArrowLeft', altKey: true, ctrlKey: true })).toBe(0)
  })

  it('have a text each, and a name for each key that is not a letter', () => {
    expect(SHORTCUTS.filter((shortcut) => !en.settings.shortcut[shortcut.name])).toEqual([])
    expect(NAMED_KEYS.filter((key) => !en.settings.key[key])).toEqual([])
  })

  it('leave full screen out where the window cannot take it', () => {
    expect(shortcutsFor({ fullscreen: false }).map((shortcut) => shortcut.name)).not.toContain('fullscreen')
    expect(shortcutsFor({ fullscreen: true })).toHaveLength(SHORTCUTS.length)
  })
})
