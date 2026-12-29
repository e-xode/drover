import { describe, expect, it, vi } from 'vitest'
import { createPress } from '../../src/shared/press'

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

  it('leaves a click without touch to act: mouse, keyboard, screen reader', () => {
    const { act, press } = setup()
    press.click()
    expect(act).toHaveBeenCalledOnce()
  })
})
