import { describe, expect, it, vi } from 'vitest'
import { focusTerminal, muteKeyboard, unmuteKeyboard, whenKeyboardHides } from '../../src/shared/focus'

function element(tag, inside = []) {
  return { matches: (selector) => selector.split(', ').includes(tag), closest: (selector) => (inside.includes(selector) ? {} : null) }
}

function page({ activeElement = element('body'), dialog = false } = {}) {
  return { activeElement, querySelector: (selector) => (dialog && selector === '[role="dialog"]' ? {} : null) }
}

function focused(state) {
  const terminal = { focus: vi.fn() }
  focusTerminal(terminal, page(state))
  return terminal.focus.mock.calls.length === 1
}

describe('terminal focus', () => {
  it('never takes the focus while a dialog is open', () => {
    expect(focused({ dialog: true, activeElement: element('input') })).toBe(false)
    expect(focused({ dialog: true })).toBe(false)
  })

  it('never takes the focus from a text field', () => {
    expect(focused({ activeElement: element('input') })).toBe(false)
    expect(focused({ activeElement: element('select') })).toBe(false)
  })

  it('takes it from a button, the page or another terminal', () => {
    expect(focused({ activeElement: element('button') })).toBe(true)
    expect(focused()).toBe(true)
    expect(focused({ activeElement: element('textarea', ['.xterm']) })).toBe(true)
  })
})

describe('on-screen keyboard', () => {
  it('stays closed when a touch screen arrives on a terminal, until it is tapped', () => {
    const area = { inputMode: '', blur: vi.fn() }
    muteKeyboard(area, true)
    expect(area.inputMode).toBe('none')
    unmuteKeyboard(area)
    expect(area.inputMode).toBe('')
    expect(area.blur).toHaveBeenCalledOnce()
  })

  it('is left alone without a touch screen', () => {
    const area = { inputMode: '', blur: vi.fn() }
    muteKeyboard(area, false)
    unmuteKeyboard(area)
    expect(area.inputMode).toBe('')
    expect(area.blur).not.toHaveBeenCalled()
  })
})

describe('a keyboard the user hides', () => {
  function screen() {
    let resized = null
    const view = {
      innerWidth: 400,
      innerHeight: 800,
      addEventListener: (type, listener) => (resized = listener),
      removeEventListener: () => (resized = null)
    }
    const act = vi.fn()
    const stop = whenKeyboardHides(act, view)
    const resize = (height, width = view.innerWidth) => {
      Object.assign(view, { innerHeight: height, innerWidth: width })
      resized?.()
    }
    return { act, stop, resize }
  }

  it('is noticed when the window grows back, not when it opens', () => {
    const { act, resize } = screen()
    resize(500)
    expect(act).not.toHaveBeenCalled()
    resize(800)
    expect(act).toHaveBeenCalledTimes(1)
  })

  it('is not taken for a rotation or a small change', () => {
    const { act, resize } = screen()
    resize(860)
    resize(1200, 700)
    expect(act).not.toHaveBeenCalled()
  })

  it('is no longer watched once stopped', () => {
    const { act, stop, resize } = screen()
    resize(500)
    stop()
    resize(800)
    expect(act).not.toHaveBeenCalled()
  })
})
