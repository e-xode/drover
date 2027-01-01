import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { HOLD_MS } from '../../src/shared/press'
import { createShortcutHold } from '../../src/shared/shortcutHold'

function setup() {
  const state = { blocked: false, disabled: false, holdable: true }
  const press = vi.fn()
  const hold = vi.fn()
  const shortcut = createShortcutHold({
    matches: (event) => event.ctrlKey && event.shiftKey && event.code === 'KeyD',
    blocked: () => state.blocked,
    disabled: () => state.disabled,
    holdable: () => state.holdable,
    press,
    hold
  })
  const fire = (type, { code = 'KeyD', key = 'D', ctrlKey = true, shiftKey = true, repeat = false } = {}) => {
    const event = { code, key, ctrlKey, shiftKey, repeat, preventDefault: vi.fn(), stopPropagation: vi.fn() }
    shortcut[type](event)
    const swallowed = event.preventDefault.mock.calls.length === 1
    expect(event.stopPropagation.mock.calls.length === 1).toBe(swallowed)
    return swallowed
  }
  const down = (options) => fire('keydown', options)
  const up = (options) => fire('keyup', options)
  const lift = (key, code) => up({ key, code })
  const counts = () => [press.mock.calls.length, hold.mock.calls.length]
  return { state, shortcut, down, up, lift, counts }
}

describe('the dictation shortcut', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it('presses when its key is released before two seconds', () => {
    const { down, up, counts } = setup()
    expect(down()).toBe(true)
    vi.advanceTimersByTime(HOLD_MS - 1)
    expect(counts()).toEqual([0, 0])
    expect(up()).toBe(true)
    vi.advanceTimersByTime(HOLD_MS)
    expect(counts()).toEqual([1, 0])
    expect(up()).toBe(false)
  })

  it('holds at two seconds while still pressed, and the release does nothing', () => {
    const { down, up, lift, counts } = setup()
    down()
    vi.advanceTimersByTime(HOLD_MS)
    expect(counts()).toEqual([0, 1])
    lift('Control', 'ControlLeft')
    expect(up()).toBe(true)
    expect(counts()).toEqual([0, 1])
  })

  it('swallows its repeats, under the dialog the hold opened too', () => {
    const { state, down, counts } = setup()
    down()
    expect(down({ repeat: true })).toBe(true)
    vi.advanceTimersByTime(HOLD_MS)
    state.blocked = true
    expect(down({ repeat: true })).toBe(true)
    expect(down({ repeat: true, ctrlKey: false, shiftKey: false })).toBe(true)
    expect(counts()).toEqual([0, 1])
  })

  it('leaves the keys of a dialog alone', () => {
    const { state, down, counts } = setup()
    state.blocked = true
    expect(down()).toBe(false)
    vi.advanceTimersByTime(HOLD_MS)
    expect(counts()).toEqual([0, 0])
  })

  it('only keeps its keys from the terminal while the mic cannot be used', () => {
    const { state, down, up, counts } = setup()
    state.disabled = true
    expect(down()).toBe(true)
    vi.advanceTimersByTime(HOLD_MS)
    up()
    expect(counts()).toEqual([0, 0])
  })

  it('presses at once where there is nothing to hold', () => {
    const { state, down, up, counts } = setup()
    state.holdable = false
    down()
    expect(counts()).toEqual([1, 0])
    expect(down({ repeat: true })).toBe(true)
    expect(up()).toBe(true)
    vi.advanceTimersByTime(HOLD_MS)
    expect(counts()).toEqual([1, 0])
  })

  it('presses when a modifier is released first, and still swallows the key', () => {
    for (const [key, code] of [['Control', 'ControlLeft'], ['Shift', 'ShiftRight'], ['Alt', 'AltLeft'], ['Meta', 'MetaLeft']]) {
      const { down, up, lift, counts } = setup()
      down()
      expect(lift(key, code)).toBe(false)
      expect(counts()).toEqual([1, 0])
      vi.advanceTimersByTime(HOLD_MS)
      expect(down({ repeat: true, ctrlKey: false, shiftKey: false })).toBe(true)
      expect(up()).toBe(true)
      expect(counts()).toEqual([1, 0])
    }
  })

  it('starts nothing once the window lost the focus, nor from a key still held when it comes back', () => {
    const { shortcut, down, up, counts } = setup()
    down()
    shortcut.blur()
    vi.advanceTimersByTime(HOLD_MS)
    expect(down({ repeat: true })).toBe(true)
    vi.advanceTimersByTime(HOLD_MS)
    up()
    expect(counts()).toEqual([0, 0])
  })

  it('starts nothing once the shortcut was withdrawn, and still keeps its key', () => {
    const { shortcut, down, up, counts } = setup()
    down()
    shortcut.cancel()
    vi.advanceTimersByTime(HOLD_MS)
    expect(down({ repeat: true })).toBe(true)
    expect(up()).toBe(true)
    expect(counts()).toEqual([0, 0])
  })

  it('does not hold under a dialog that opened meanwhile', () => {
    const { state, down, up, counts } = setup()
    down()
    state.blocked = true
    vi.advanceTimersByTime(HOLD_MS)
    state.blocked = false
    up()
    expect(counts()).toEqual([0, 0])
  })

  it('leaves the release a press when there stopped being anything to hold', () => {
    const { state, down, up, counts } = setup()
    down()
    state.holdable = false
    vi.advanceTimersByTime(HOLD_MS)
    up()
    expect(counts()).toEqual([1, 0])
  })
})
