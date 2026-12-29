import { effectScope, ref } from 'vue'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createSendOffer } from '../../src/shared/sendOffer'
import { SWAP_GUARD_MS } from '../../src/shared/tapGuard'
import { useSend } from '../../src/shared/useSend'
import { useSpotPresses } from '../../src/shared/useSpotPresses'

function fakePane(kind = 'claude') {
  const offer = createSendOffer(() => kind)
  const sent = []
  return {
    offer,
    sent,
    submit() {
      if (!offer.echoed.value) {
        return false
      }
      offer.withdraw()
      sent.push('\r')
      return true
    }
  }
}

function offered(kind) {
  const pane = fakePane(kind)
  pane.offer.inserted()
  pane.offer.filled(true)
  return pane
}

function setup({ pane = offered(), state = null, held = '' } = {}) {
  const reads = []
  const reports = []
  const onScreen = ref('m1/tab-1')
  const send = useSend({
    readHold: () => new Promise((resolve, reject) => reads.push({ answer: (value = held) => resolve(value), fail: reject })),
    panes: () => ({ 'tab-1': pane }),
    tabs: () => [{ tmuxName: 'tab-1', state }],
    shown: () => onScreen.value,
    report: (key) => reports.push(key)
  })
  return { pane, reads, reports, onScreen, send }
}

describe('what the arrow sends', () => {
  it('is one Enter, after the state of the tab was read', async () => {
    const { pane, reads, reports, send } = setup()
    const done = send.submit('tab-1')
    expect(send.sending.value).toBe(true)
    expect(pane.sent).toEqual([])
    reads[0].answer()
    await done
    expect(pane.sent).toEqual(['\r'])
    expect(send.sending.value).toBe(false)
    expect(reports).toEqual([''])
  })

  it('is one Enter for two taps', async () => {
    const { pane, reads, send } = setup()
    const first = send.submit('tab-1')
    const second = send.submit('tab-1')
    expect(reads).toHaveLength(1)
    reads[0].answer()
    await Promise.all([first, second])
    expect(pane.sent).toEqual(['\r'])
  })

  it('is nothing to an agent that waits for an answer', async () => {
    const { pane, reads, reports, send } = setup({ state: { name: 'working' }, held: 'waiting' })
    const done = send.submit('tab-1')
    reads[0].answer()
    await done
    expect(pane.sent).toEqual([])
    expect(reports).toEqual([''])
  })

  it('is nothing when the state of an agent that reports one could not be read, and says so', async () => {
    const { pane, reads, reports, send } = setup({ state: { name: 'done' } })
    const done = send.submit('tab-1')
    reads[0].answer('unread')
    await done
    expect(pane.sent).toEqual([])
    expect(reports).toEqual(['', 'prompt.unsent'])
    expect(pane.offer.echoed.value).toBe(true)
  })

  it('takes a failed read for one that could not be done', async () => {
    const error = vi.spyOn(console, 'error').mockImplementation(() => {})
    const { pane, reads, reports, send } = setup({ state: { name: 'done' } })
    const done = send.submit('tab-1')
    reads[0].fail(new Error('gone'))
    await done
    expect([pane.sent, reports.at(-1), send.sending.value]).toEqual([[], 'prompt.unsent', false])
    error.mockRestore()
  })

  it('goes to an agent that reports no state without that guard', async () => {
    const { pane, reads, send } = setup()
    const done = send.submit('tab-1')
    reads[0].answer('unread')
    await done
    expect(pane.sent).toEqual(['\r'])
  })

  it('is nothing once another screen is shown, or once something was typed during the read', async () => {
    for (const change of [({ onScreen }) => (onScreen.value = 'm1/tab-2'), ({ onScreen }) => (onScreen.value = ''), ({ pane }) => pane.offer.withdraw()]) {
      const harness = setup()
      const done = harness.send.submit('tab-1')
      change(harness)
      harness.reads[0].answer()
      await done
      expect(harness.pane.sent).toEqual([])
    }
  })

  it('is nothing from a shell, where nothing is offered', async () => {
    const { pane, reads, send } = setup({ pane: offered('bash') })
    expect(pane.offer.pending.value).toBe(false)
    const done = send.submit('tab-1')
    reads[0].answer()
    await done
    expect(pane.sent).toEqual([])
  })
})

describe('when the arrow is offered', () => {
  it('waits for Claude Code to show the words, and goes once its prompt is emptied', () => {
    const { offer } = fakePane('claude')
    offer.filled(true)
    expect(offer.pending.value).toBe(false)
    offer.inserted()
    offer.filled(false)
    expect([offer.pending.value, offer.echoed.value]).toEqual([true, false])
    offer.filled(true)
    expect(offer.echoed.value).toBe(true)
    offer.inserted()
    expect(offer.echoed.value).toBe(true)
    offer.filled(false)
    expect([offer.pending.value, offer.echoed.value]).toEqual([false, false])
  })

  it('is at once for OpenCode, whose empty prompt is not told apart', () => {
    const { offer } = fakePane('opencode')
    offer.inserted()
    expect(offer.echoed.value).toBe(true)
    offer.filled(false)
    expect(offer.echoed.value).toBe(true)
    offer.withdraw()
    expect(offer.echoed.value).toBe(false)
  })
})

describe('the fingers on the two controls', () => {
  let now = 0
  const scopes = []

  beforeEach(() => {
    now = 10000
    vi.spyOn(performance, 'now').mockImplementation(() => now)
  })

  afterEach(() => {
    scopes.splice(0).forEach((scope) => scope.stop())
    vi.restoreAllMocks()
  })

  function controls(start = {}) {
    const live = ref({ recording: false, paired: false, arrow: false, ...start })
    const done = []
    const scope = effectScope()
    scopes.push(scope)
    const presses = scope.run(() =>
      useSpotPresses({
        live: () => live.value,
        dictate: () => done.push('dictate'),
        stop: () => done.push('stop'),
        send: () => done.push('send')
      })
    )
    const change = (next) => (live.value = { ...live.value, ...next })
    return { ...presses, change, done }
  }

  const finger = (target) => ({ preventDefault() {}, currentTarget: target, changedTouches: [{ identifier: 1, clientX: 5, clientY: 5 }] })
  const button = { disabled: false, getBoundingClientRect: () => ({ left: 0, top: 0, right: 48, bottom: 48 }) }
  const tap = (press) => {
    press.touchstart(finger(button))
    press.touchend(finger(button))
  }

  it('do not start a new dictation with the second tap of a double tap on the square', () => {
    const { mic, change, done } = controls({ recording: true, paired: true })
    tap(mic)
    change({ recording: false })
    now += 100
    tap(mic)
    expect(done).toEqual(['stop'])
    now += SWAP_GUARD_MS
    tap(mic)
    expect(done).toEqual(['stop', 'dictate'])
  })

  it('stop a dictation however soon', () => {
    const { mic, change, done } = controls()
    change({ recording: true, paired: true })
    tap(mic)
    expect(done).toEqual(['stop'])
  })

  it('do not send with a tap meant for what was there before the arrow', () => {
    const { arrow, mic, change, done } = controls({ paired: true })
    change({ arrow: true })
    now += 100
    tap(arrow)
    expect(done).toEqual([])
    now += SWAP_GUARD_MS
    tap(arrow)
    expect(done).toEqual(['send'])
    change({ arrow: false, paired: false })
    now += 100
    tap(mic)
    expect(done).toEqual(['send'])
  })

  it('keep under a finger what was there when it came down', () => {
    const { mic, shown, change, done } = controls({ recording: true, paired: true })
    mic.touchstart(finger(button))
    change({ recording: false, arrow: true })
    expect(shown.value).toMatchObject({ recording: true, arrow: false })
    mic.touchend(finger(button))
    expect(done).toEqual(['stop'])
    expect(shown.value).toMatchObject({ recording: false, arrow: true })
  })
})
