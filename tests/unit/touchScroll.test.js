import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createTouchScroll } from '../../src/panes/touchScroll'

function setup({ mouse = 'none', buffer = 'normal', top = 0, bottom = 1000 } = {}) {
  const listeners = {}
  const wheels = []
  const frames = new Map()
  const clock = { time: 0 }
  let next = 0
  const active = { type: buffer, viewportY: 500 }
  const terminal = {
    rows: 30,
    modes: { mouseTrackingMode: mouse },
    buffer: { active },
    scrollLines: vi.fn((rows) => {
      active.viewportY = Math.min(bottom, Math.max(top, active.viewportY + rows))
    }),
    element: {
      querySelector: () => ({ getBoundingClientRect: () => ({ height: 600 }) }),
      addEventListener: (type, listener) => (listeners[type] = listener),
      removeEventListener: (type) => delete listeners[type],
      dispatchEvent: (event) => wheels.push(event.deltaY)
    }
  }
  const scroll = createTouchScroll(terminal, {
    requestFrame: (step) => {
      next += 1
      frames.set(next, step)
      return next
    },
    cancelFrame: (id) => frames.delete(id),
    now: () => clock.time
  })
  const touches = (...ys) => ({ touches: ys.map((clientY, identifier) => ({ identifier, clientX: 10, clientY })) })
  const down = (y) => listeners.touchstart(touches(y))
  const move = (y, after = 16) => {
    clock.time += after
    listeners.touchmove(touches(y))
  }
  const up = () => listeners.touchend({ touches: [] })
  const run = () => {
    let count = 0
    while (frames.size && count < 1000) {
      const [id, step] = frames.entries().next().value
      frames.delete(id)
      clock.time += 16
      step()
      count += 1
    }
    return count
  }
  const lines = () => terminal.scrollLines.mock.calls.reduce((sum, [rows]) => sum + rows, 0)
  return { listeners, wheels, frames, terminal, scroll, touches, down, move, up, run, lines, clock }
}

describe('finger scrolling', () => {
  beforeEach(() =>
    vi.stubGlobal(
      'WheelEvent',
      class {
        constructor(type, init) {
          Object.assign(this, init, { type })
        }
      }
    )
  )
  afterEach(() => vi.unstubAllGlobals())

  it('ignores a tap that moves a little', () => {
    const { down, move, up, lines, scroll, frames } = setup()
    down(300)
    move(295)
    up()
    expect(lines()).toBe(0)
    expect(frames.size).toBe(0)
    expect(scroll.consumeDrag()).toBe(false)
  })

  it('moves whole rows and keeps the remainder', () => {
    const { down, move, lines } = setup()
    down(300)
    move(270, 200)
    expect(lines()).toBe(1)
    move(260, 200)
    expect(lines()).toBe(2)
    move(320, 200)
    expect(lines()).toBe(-1)
  })

  it('sends one wheel report for three rows when the program follows the mouse', () => {
    const { down, move, wheels, lines } = setup({ mouse: 'vt200', buffer: 'alternate' })
    down(300)
    move(180, 200)
    expect(wheels).toEqual([1, 1])
    move(300, 200)
    expect(wheels).toEqual([1, 1, -1, -1])
    expect(lines()).toBe(0)
  })

  it('sends one wheel step per row on the alternate screen, without momentum', () => {
    const { down, move, up, wheels, frames, lines } = setup({ buffer: 'alternate' })
    down(300)
    move(200)
    up()
    expect(wheels).toEqual([1, 1, 1, 1, 1])
    expect(frames.size).toBe(0)
    expect(lines()).toBe(0)
  })

  it('leaves two fingers alone', () => {
    const { listeners, touches, down, move, lines } = setup()
    down(300)
    listeners.touchstart(touches(300, 320))
    move(100)
    expect(lines()).toBe(0)
  })

  it('goes on after a fast drag, slows down and stops asking for frames', () => {
    const { down, move, up, run, lines, frames } = setup()
    down(500)
    move(460)
    move(420)
    const dragged = lines()
    up()
    const count = run()
    expect(lines()).toBeGreaterThan(dragged)
    expect(count).toBeGreaterThan(5)
    expect(count).toBeLessThan(200)
    expect(frames.size).toBe(0)
  })

  it('travels no further than one short frame after the application was hidden', () => {
    const { down, move, up, frames, clock, lines } = setup()
    down(500)
    move(460)
    move(420)
    const dragged = lines()
    up()
    const step = frames.values().next().value
    frames.clear()
    clock.time += 600000
    step()
    expect(lines() - dragged).toBeLessThan(20)
  })

  it('has no momentum after a slow drag or a finger that rested', () => {
    const slow = setup()
    slow.down(500)
    slow.move(470, 200)
    slow.up()
    expect(slow.frames.size).toBe(0)
    const rested = setup()
    rested.down(500)
    rested.move(400)
    rested.move(400, 300)
    rested.up()
    expect(rested.frames.size).toBe(0)
  })

  it('stops the momentum at the end of the buffer', () => {
    const { down, move, up, run } = setup({ bottom: 505 })
    down(500)
    move(440)
    move(420)
    up()
    expect(run()).toBeLessThan(5)
  })

  it('stops the momentum on a touch, on stop and on dispose, and listens no more', () => {
    for (const end of [(t) => t.down(300), (t) => t.scroll.stop(), (t) => t.scroll.dispose()]) {
      const state = setup()
      state.down(500)
      state.move(420)
      state.up()
      expect(state.frames.size).toBe(1)
      end(state)
      expect(state.frames.size).toBe(0)
    }
    const disposed = setup()
    disposed.scroll.dispose()
    expect(Object.keys(disposed.listeners)).toEqual([])
  })

  it('tells a drag once, so that its click does not open the keyboard', () => {
    const { down, move, up, scroll } = setup()
    down(500)
    move(470, 200)
    up()
    expect(scroll.consumeDrag()).toBe(true)
    expect(scroll.consumeDrag()).toBe(false)
    down(500)
    move(470, 200)
    up()
    down(500)
    up()
    expect(scroll.consumeDrag()).toBe(false)
  })
})
