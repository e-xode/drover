import { describe, expect, it, vi } from 'vitest'
import { createHeldOutput } from '../../src/panes/heldOutput'

function setup(options = {}) {
  const written = []
  const parsed = []
  const terminal = {
    write(data, done) {
      if (data !== '') {
        written.push(data)
      }
      if (done) {
        parsed.push(done)
      }
    }
  }
  const caughtUp = vi.fn()
  const overflowed = vi.fn(() => held.release())
  const held = createHeldOutput(terminal, { overflowed, caughtUp, ...options })
  return { held, written, caughtUp, overflowed, parse: () => parsed.splice(0).forEach((done) => done()) }
}

const bytes = (...values) => Uint8Array.from(values)

describe('output held while a selection is open', () => {
  it('passes straight through when nothing is held', () => {
    const { held, written } = setup()
    held.write(bytes(1))
    expect(written).toEqual([bytes(1)])
    expect(held.behind()).toBe(false)
  })

  it('writes nothing while held, then everything in order', () => {
    const { held, written, caughtUp, parse } = setup()
    held.hold()
    held.write(bytes(1))
    held.hold()
    held.write(bytes(2))
    expect(written).toEqual([])
    held.release()
    expect(written).toEqual([bytes(1), bytes(2)])
    expect(held.behind()).toBe(true)
    expect(caughtUp).not.toHaveBeenCalled()
    parse()
    expect(held.behind()).toBe(false)
    expect(caughtUp).toHaveBeenCalledTimes(1)
  })

  it('stays behind until every release has been parsed', () => {
    const { held, parse } = setup()
    held.hold()
    held.release()
    held.hold()
    held.release()
    expect(held.behind()).toBe(true)
    parse()
    expect(held.behind()).toBe(false)
  })

  it('asks to close above its limit, losing nothing', () => {
    const { held, written, overflowed } = setup({ limit: 2 })
    held.hold()
    held.write(bytes(1, 2))
    expect(overflowed).not.toHaveBeenCalled()
    held.write(bytes(3))
    expect(overflowed).toHaveBeenCalledTimes(1)
    expect(written).toEqual([bytes(1, 2), bytes(3)])
  })

  it('does nothing on a release without a hold, and writes nothing once dropped', () => {
    const { held, written, caughtUp, parse } = setup()
    held.release()
    held.hold()
    held.write(bytes(1))
    held.drop()
    held.release()
    parse()
    expect(written).toEqual([])
    expect(caughtUp).not.toHaveBeenCalled()
  })
})
