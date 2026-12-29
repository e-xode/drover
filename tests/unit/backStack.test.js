import { describe, expect, it } from 'vitest'
import { createBackStack } from '../../src/shared/backStack'

function setup(left = 0) {
  const jobs = []
  let popped = null
  const history = {
    depth: left,
    left: false,
    state: left ? { droverBack: left } : null,
    pushState() {
      this.depth += 1
    },
    go(steps) {
      this.depth += steps
      jobs.push(() => popped())
    }
  }
  const view = { addEventListener: (type, listener) => (popped = listener) }
  const stack = createBackStack(history, view, (job) => jobs.push(job))
  const run = () => {
    while (jobs.length) {
      jobs.shift()()
    }
  }
  const back = () => {
    if (history.depth === 0) {
      history.left = true
      return
    }
    history.depth -= 1
    popped()
    run()
  }
  const closed = []
  const add = (name, rank = 1) => stack.add(rank, () => closed.push(name))
  return { history, run, back, closed, add }
}

describe('the back button of a phone', () => {
  it('closes the dialog, then the session, then leaves', () => {
    const { history, run, back, closed, add } = setup()
    add('session', 0)
    add('dialog')
    run()
    expect(history.depth).toBe(2)
    back()
    back()
    expect(closed).toEqual(['dialog', 'session'])
    back()
    expect(history.left).toBe(true)
  })

  it('closes what is on top even when the screen under it came later', () => {
    const { run, back, closed, add } = setup()
    add('panel')
    add('session', 0)
    run()
    back()
    back()
    expect(closed).toEqual(['panel', 'session'])
  })

  it('drops the entry of what was closed on the screen', () => {
    const { history, run, closed, add } = setup()
    const release = add('session', 0)
    const dialog = add('dialog')
    run()
    dialog()
    run()
    expect(history.depth).toBe(1)
    release()
    release()
    run()
    expect(history.depth).toBe(0)
    expect(closed).toEqual([])
  })

  it('keeps one entry when a dialog takes the place of another', () => {
    const { history, run, back, closed, add } = setup()
    const first = add('first')
    run()
    first()
    add('second')
    run()
    expect(history.depth).toBe(1)
    back()
    expect(closed).toEqual(['second'])
  })

  it('unwinds the entries a reload left behind', () => {
    const { history, run } = setup(2)
    run()
    expect(history.depth).toBe(0)
  })

  it('keeps one of the entries left behind for the layer of the new page', () => {
    const { history, run, back, closed, add } = setup(2)
    add('demonstration', 0)
    run()
    expect(history.depth).toBe(1)
    back()
    expect(closed).toEqual(['demonstration'])
    back()
    expect(history.left).toBe(true)
  })
})
