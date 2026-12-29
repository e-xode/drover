import { describe, expect, it } from 'vitest'
import { readOpenRows, tabGroup, toggleRow } from '../../src/shared/keyRow'
import { statusReportHandler } from '../../src/shared/statusReport'
import { createTapGuard } from '../../src/shared/tapGuard'
import { leaveTextField } from '../../src/shared/focus'

function store() {
  const values = new Map()
  return { getItem: (key) => values.get(key) ?? null, setItem: (key, value) => values.set(key, value) }
}

describe('the fold of the row of keys', () => {
  it('is closed at first and remembered apart for agents and shells', () => {
    const storage = store()
    expect(readOpenRows(storage)).toEqual({ agent: false, shell: false })
    toggleRow('claude', storage)
    expect(readOpenRows(storage)).toEqual({ agent: true, shell: false })
    toggleRow('bash', storage)
    toggleRow('opencode', storage)
    expect(readOpenRows(storage)).toEqual({ agent: false, shell: true })
    expect(tabGroup('codex')).toBe('agent')
  })
})

describe('keys that just changed under the finger', () => {
  it('ignore taps for half a second', () => {
    let time = 1000
    const guard = createTapGuard(() => time)
    expect(guard.accepts()).toBe(true)
    guard.swap()
    time = 1499
    expect(guard.accepts()).toBe(false)
    time = 1500
    expect(guard.accepts()).toBe(true)
  })
})

describe('an armed Ctrl', () => {
  it('takes the focus out of a text field, not out of a terminal', () => {
    let left = 0
    const held = (inTerminal) => ({
      activeElement: { matches: () => true, closest: () => (inTerminal ? {} : null), blur: () => (left += 1) }
    })
    leaveTextField(held(true))
    expect(left).toBe(0)
    leaveTextField(held(false))
    expect(left).toBe(1)
  })
})

describe('a status report in the terminal', () => {
  it('is told without being read, and the question about them is not', () => {
    let told = 0
    const handle = statusReportHandler(() => (told += 1))
    expect(handle('state=working')).toBe(true)
    expect(handle('?')).toBe(true)
    expect(told).toBe(1)
  })
})
