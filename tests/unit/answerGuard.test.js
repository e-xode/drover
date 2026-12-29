import { describe, expect, it } from 'vitest'
import { SWAP_GUARD_MS, createTapGuard, guardedAnswer } from '../../src/shared/tapGuard'

function keys() {
  let time = 10_000
  const sent = []
  const guard = createTapGuard(() => time)
  const press = (sequence) => guardedAnswer(guard, (value) => sent.push(value), sequence)
  return { sent, press, wait: (ms) => (time += ms) }
}

describe('the answer keys', () => {
  it('ignore a second tap after an answer, so that it cannot reach the next question', () => {
    const { sent, press, wait } = keys()
    press('2')
    press('2')
    press('\r')
    wait(SWAP_GUARD_MS)
    press('1')
    expect(sent).toEqual(['2', '1'])
  })

  it('let the arrows repeat', () => {
    const { sent, press } = keys()
    press('\x1b[B')
    press('\x1b[B')
    press('\x1b[A')
    expect(sent).toHaveLength(3)
  })
})
