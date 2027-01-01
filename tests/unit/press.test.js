import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { HOLD_MS, SLOP_PX, createPress } from '../../src/shared/press'

function button({ disabled = false, top = 100 } = {}) {
  const target = { disabled, top, getBoundingClientRect: () => ({ left: 300, right: 348, top: target.top, bottom: target.top + 48 }) }
  return target
}

function setup(target = button()) {
  const act = vi.fn()
  const held = vi.fn()
  const released = vi.fn()
  const press = createPress({ act, held, released })
  const prevented = vi.fn()
  const fire = (type, { id = 1, x = 324, y = 124 } = {}) =>
    press[type]({ currentTarget: target, changedTouches: [{ identifier: id, clientX: x, clientY: y }], preventDefault: prevented })
  return { act, held, released, press, prevented, fire, target }
}

describe('a finger on the mic', () => {
  it('acts once when it lifts, and keeps the browser from turning it into a click', () => {
    const { act, held, released, prevented, fire } = setup()
    fire('touchstart')
    expect(act).not.toHaveBeenCalled()
    expect(held).toHaveBeenCalledOnce()
    fire('touchend')
    expect(act).toHaveBeenCalledOnce()
    expect(released).toHaveBeenCalledOnce()
    expect(prevented).toHaveBeenCalledTimes(2)
  })

  it('does nothing when it slides off or is cancelled', () => {
    const { act, released, fire } = setup()
    fire('touchstart')
    fire('touchend', { x: 200 })
    fire('touchstart')
    fire('touchcancel')
    fire('touchend')
    expect(act).not.toHaveBeenCalled()
    expect(released).toHaveBeenCalledTimes(2)
  })

  it('does nothing once it has moved further than a tap does, where a move cancels', () => {
    const act = vi.fn()
    const target = button()
    const press = createPress({ act, slop: SLOP_PX })
    const fire = (type, y) => press[type]({ currentTarget: target, changedTouches: [{ identifier: 1, clientX: 324, clientY: y }], preventDefault: () => {} })
    fire('touchstart', 140)
    fire('touchmove', 140 - SLOP_PX - 1)
    fire('touchend', 110)
    expect(act).not.toHaveBeenCalled()
    fire('touchstart', 140)
    fire('touchmove', 140 - SLOP_PX)
    fire('touchend', 140 - SLOP_PX)
    expect(act).toHaveBeenCalledOnce()
  })

  it('is followed alone: a second finger neither acts nor releases', () => {
    const { act, held, released, fire } = setup()
    fire('touchstart', { id: 1 })
    fire('touchstart', { id: 2 })
    fire('touchend', { id: 2 })
    expect(held).toHaveBeenCalledOnce()
    expect(released).not.toHaveBeenCalled()
    fire('touchend', { id: 1 })
    expect(act).toHaveBeenCalledOnce()
  })

  it('reaches nothing on a button that is inactive when it lifts', () => {
    const { act, target, fire } = setup()
    fire('touchstart')
    target.disabled = true
    fire('touchend')
    expect(act).not.toHaveBeenCalled()
  })

  it('reaches nothing with a press that began while the button was inactive', () => {
    const { act, target, fire } = setup(button({ disabled: true }))
    fire('touchstart')
    target.disabled = false
    fire('touchend')
    expect(act).not.toHaveBeenCalled()
  })

  it('leaves a click without touch to act: mouse, keyboard, screen reader', () => {
    const { act, press } = setup()
    press.click()
    expect(act).toHaveBeenCalledOnce()
  })
})

describe('a finger held on the mic', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  function holding({ target = button(), holdable, slop } = {}) {
    const act = vi.fn()
    const hold = vi.fn()
    const held = vi.fn()
    const released = vi.fn()
    const press = createPress({ act, hold, held, released, holdable, slop })
    const fire = (type, { x = 324, y = 124 } = {}) => press[type]({ currentTarget: target, changedTouches: [{ identifier: 1, clientX: x, clientY: y }], preventDefault: () => {} })
    return { act, hold, held, released, fire, target }
  }

  it('holds after two seconds, while still pressed', () => {
    const { act, hold, released, fire } = holding()
    fire('touchstart')
    vi.advanceTimersByTime(HOLD_MS - 1)
    expect(hold).not.toHaveBeenCalled()
    vi.advanceTimersByTime(1)
    expect(HOLD_MS).toBe(2000)
    expect(hold).toHaveBeenCalledOnce()
    expect(released).toHaveBeenCalledOnce()
    expect(hold.mock.invocationCallOrder[0]).toBeLessThan(released.mock.invocationCallOrder[0])
    fire('touchend')
    expect(act).not.toHaveBeenCalled()
    expect(hold).toHaveBeenCalledOnce()
    expect(released).toHaveBeenCalledOnce()
  })

  it('stays silent when the touch is cancelled after it held', () => {
    const { act, released, fire } = holding()
    fire('touchstart')
    vi.advanceTimersByTime(HOLD_MS)
    fire('touchcancel')
    expect(released).toHaveBeenCalledOnce()
    fire('touchstart')
    fire('touchend')
    expect(act).toHaveBeenCalledOnce()
    expect(released).toHaveBeenCalledTimes(2)
  })

  it('stays a tap when it lifts sooner', () => {
    const { act, hold, fire } = holding()
    fire('touchstart')
    vi.advanceTimersByTime(HOLD_MS - 1)
    fire('touchend')
    expect(act).toHaveBeenCalledOnce()
    vi.advanceTimersByTime(HOLD_MS)
    expect(hold).not.toHaveBeenCalled()
  })

  it('does nothing once it has slid off, however long it is held', () => {
    const { act, hold, fire } = holding()
    fire('touchstart')
    fire('touchmove', { x: 200 })
    vi.advanceTimersByTime(HOLD_MS)
    fire('touchend', { x: 200 })
    expect(act).not.toHaveBeenCalled()
    expect(hold).not.toHaveBeenCalled()
  })

  it('does not hold once a move has cancelled the press', () => {
    const { hold, fire } = holding({ slop: SLOP_PX })
    fire('touchstart')
    fire('touchmove', { y: 124 + SLOP_PX + 1 })
    vi.advanceTimersByTime(HOLD_MS)
    expect(hold).not.toHaveBeenCalled()
  })

  it('does not hold on an inactive button', () => {
    const { act, hold, fire, target } = holding()
    fire('touchstart')
    target.disabled = true
    vi.advanceTimersByTime(HOLD_MS)
    fire('touchend')
    expect(act).not.toHaveBeenCalled()
    expect(hold).not.toHaveBeenCalled()
  })

  it('leaves the release a tap where there is nothing to hold', () => {
    const { act, hold, fire } = holding({ holdable: () => false })
    fire('touchstart')
    vi.advanceTimersByTime(HOLD_MS)
    fire('touchend')
    expect(act).toHaveBeenCalledOnce()
    expect(hold).not.toHaveBeenCalled()
  })
})

function screen() {
  const listeners = new Map()
  const fire = (name, { x = 324, y = 124, button = 0 } = {}) => listeners.get(name)?.({ clientX: x, clientY: y, button })
  return {
    listeners,
    addEventListener: (name, listener) => listeners.set(name, listener),
    removeEventListener: (name, listener) => listeners.get(name) === listener && listeners.delete(name),
    move: (point) => fire('mousemove', point),
    release: (point) => fire('mouseup', point)
  }
}

describe('a mouse on the mic', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  function pointed() {
    const target = button()
    const view = screen()
    const act = vi.fn()
    const hold = vi.fn()
    const press = createPress({ act, hold, view: () => view })
    const down = (pressed = 0) => press.mousedown({ currentTarget: target, button: pressed, clientX: 324, clientY: 124 })
    const up = (point) => {
      view.release(point)
      press.click({ detail: 1 })
    }
    return { act, hold, view, down, up, target }
  }

  it('acts once for a click', () => {
    const { act, hold, view, down, up } = pointed()
    down()
    up()
    expect([act.mock.calls.length, hold.mock.calls.length, view.listeners.size]).toEqual([1, 0, 0])
  })

  it('holds after two seconds without a release, which then does nothing', () => {
    const { act, hold, view, down, up } = pointed()
    down()
    vi.advanceTimersByTime(HOLD_MS)
    expect(hold).toHaveBeenCalledOnce()
    up()
    expect([act.mock.calls.length, hold.mock.calls.length, view.listeners.size]).toEqual([0, 1, 0])
  })

  it('does not hold once the pointer has left the button', () => {
    const { act, hold, view, down, up } = pointed()
    down()
    view.move({ x: 200 })
    vi.advanceTimersByTime(HOLD_MS)
    up({ x: 200 })
    expect([act.mock.calls.length, hold.mock.calls.length]).toEqual([0, 0])
  })

  it('does nothing when it lets go outside, with another button, or on an inactive button', () => {
    const { act, hold, view, down, up, target } = pointed()
    down()
    up({ x: 200 })
    down(2)
    expect(view.listeners.size).toBe(0)
    down()
    target.disabled = true
    up()
    expect([act.mock.calls.length, hold.mock.calls.length]).toEqual([0, 0])
  })

  it('starts over when the release was never seen', () => {
    const { act, view, down, up } = pointed()
    down()
    down()
    expect([...view.listeners.keys()]).toEqual(['mouseup', 'mousemove'])
    up()
    expect(act).toHaveBeenCalledOnce()
  })

  it('follows no move where there is nothing to hold, as on the arrow', () => {
    const view = screen()
    const press = createPress({ act: () => {}, view: () => view })
    press.mousedown({ currentTarget: button(), button: 0, clientX: 324, clientY: 124 })
    expect([...view.listeners.keys()]).toEqual(['mouseup'])
  })
})
