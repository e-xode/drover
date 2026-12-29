import { describe, expect, it } from 'vitest'
import {
  GRACE_MS,
  UNSENT_WINDOW_MS,
  afterAsked,
  afterExit,
  attemptsAfter,
  exitCause,
  inGrace,
  isOffline,
  isReturning,
  isTyped,
  mayBeUnsent,
  mayPass,
  openingState,
  reattachPlan,
  reattaches,
  reattachesOnReturn,
  retriesAlone,
  retryDelay,
  stillAttached,
  veilOf
} from '../../src/shared/link'

function failed(code) {
  return { state: 'error', error: { code, message: '' } }
}

function settled(code) {
  return { ...failed(code), settled: true }
}

describe('link of a machine', () => {
  it('retries alone what may pass, and a machine that is only slow', () => {
    for (const code of ['timeout', 'unreachable', 'ssh', 'link_lost']) {
      expect(retriesAlone(failed(code)), code).toBe(true)
    }
    expect(retriesAlone({ state: 'busy', error: null })).toBe(true)
  })

  it('never retries alone a refused key or a host key to check', () => {
    for (const code of ['auth_failed', 'host_key_changed', 'host_key_unknown', 'key_unknown', 'windows_machine', 'tmux_missing']) {
      expect(retriesAlone(failed(code)), code).toBe(false)
    }
    expect(retriesAlone({ state: 'loading', error: { code: 'timeout' } })).toBe(false)
    expect(retriesAlone(undefined)).toBe(false)
  })

  it('waits 5, 10, 20, 40 then 60 seconds between two attempts', () => {
    expect([1, 2, 3, 4, 5, 6, 30].map(retryDelay)).toEqual([5000, 10000, 20000, 40000, 60000, 60000, 60000])
  })

  it('is offline in the column only where a session can carry the message, and only once it lasted', () => {
    const sessions = [{ name: 'api' }]
    expect(GRACE_MS).toBe(20000)
    expect(isOffline(settled('timeout'), sessions)).toBe(true)
    expect(isOffline({ state: 'loading', error: { code: 'link_lost' }, settled: true }, sessions)).toBe(true)
    expect(isOffline(failed('timeout'), sessions)).toBe(false)
    expect(isReturning(failed('timeout'), sessions)).toBe(true)
    expect(isReturning(settled('timeout'), sessions)).toBe(false)
    expect(isReturning(failed('timeout'), [])).toBe(false)
    expect(isOffline(settled('timeout'), [])).toBe(false)
    expect(isOffline(settled('auth_failed'), sessions)).toBe(false)
    expect(isOffline(failed('host_key_changed'), sessions)).toBe(false)
    expect(inGrace(failed('auth_failed'))).toBe(false)
    expect(inGrace(undefined)).toBe(false)
    expect(isOffline({ state: 'busy', error: null }, sessions)).toBe(false)
    expect(isOffline({ state: 'ok', error: null }, sessions)).toBe(false)
  })
})

describe('link of a terminal', () => {
  it('shows nothing red when a terminal ends by itself', () => {
    const next = afterExit({ lost: false, failure: null, stopped: false, attempts: 0 })
    expect(next).toEqual({ state: 'ended', retryIn: 1500 })
    expect(veilOf(next.state, '', undefined)).toBe(null)
    expect(openingState(next.state)).toBe('connecting')
    expect(veilOf('connecting', 'timeout', failed('timeout'))).toBe(null)
  })

  it('is lost when the link went away or the terminal could not be opened', () => {
    expect(afterExit({ lost: true, failure: null, stopped: false, attempts: 0 })).toEqual({ state: 'lost', retryIn: 1500 })
    expect(afterExit({ lost: false, failure: { code: 'unreachable' }, stopped: false, attempts: 2 })).toEqual({ state: 'lost', retryIn: 6000 })
    expect(openingState('lost')).toBe('reconnecting')
    expect(openingState('failed')).toBe('reconnecting')
    expect(openingState('reconnecting')).toBe('reconnecting')
  })

  it('gives up after four attempts, or at once on what another attempt cannot change', () => {
    expect(afterExit({ lost: true, failure: null, stopped: false, attempts: 3 }).retryIn).toBe(12000)
    expect(afterExit({ lost: true, failure: null, stopped: false, attempts: 4 })).toEqual({ state: 'failed', retryIn: null })
    expect(afterExit({ lost: false, failure: { code: 'auth_failed' }, stopped: true, attempts: 0 })).toEqual({ state: 'failed', retryIn: null })
  })

  it('never veils an attached terminal, whatever the machine listing says', () => {
    expect(veilOf('attached', 'link_lost', failed('timeout'))).toBe(null)
  })

  it('veils a lost terminal calmly, then in red once the machine stayed away', () => {
    const cause = exitCause({ lost: true, failure: null })
    expect(veilOf('lost', cause, failed('link_lost'))).toEqual({ message: 'errors.link_lost', calm: true, retrying: false, immediate: false })
    expect(veilOf('reconnecting', cause, { state: 'ok' })).toEqual({ message: 'errors.link_lost', calm: true, retrying: true, immediate: false })
    expect(veilOf('failed', cause, failed('link_lost')).calm).toBe(true)
    expect(veilOf('lost', cause, settled('link_lost')).calm).toBe(false)
    expect(veilOf('reconnecting', cause, settled('link_lost'))).toMatchObject({ calm: false, retrying: true })
    expect(veilOf('failed', cause, settled('link_lost')).calm).toBe(false)
    expect(veilOf('failed', cause, { state: 'ok' }).calm).toBe(false)
  })

  it('is red at once on what another attempt cannot change', () => {
    for (const code of ['auth_failed', 'host_key_changed', 'windows_machine', 'key_locked']) {
      expect(veilOf('lost', code, { state: 'ok' }).calm, code).toBe(false)
      expect(veilOf('failed', code, failed(code)).calm, code).toBe(false)
    }
  })

  it('is calm and shown at once while an asked attempt runs', () => {
    expect(veilOf('reconnecting', 'unreachable', settled('unreachable'), true)).toMatchObject({ calm: true, immediate: true })
    expect(veilOf('reconnecting', 'auth_failed', failed('auth_failed'), true)).toMatchObject({ calm: true, immediate: true })
  })

  it('reattaches at once only the first time, when the machine has just answered', () => {
    const lost = { lost: true, failure: null, stopped: false }
    expect(afterExit({ ...lost, attempts: 0, reachable: true })).toEqual({ state: 'lost', retryIn: 0 })
    expect(afterExit({ ...lost, attempts: 1, reachable: true }).retryIn).toBe(3000)
    expect(afterExit({ ...lost, attempts: 0, reachable: false }).retryIn).toBe(1500)
    expect(afterExit({ lost: false, failure: { code: 'ssh' }, stopped: false, attempts: 0, reachable: true }).retryIn).toBe(1500)
  })

  it('reattaches on return unless the machine refused or lacks what the tab needs', () => {
    const tab = { engine: true }
    expect(reattachesOnReturn({ state: 'ok', needs: null }, tab)).toBe(true)
    expect(reattachesOnReturn(failed('timeout'), tab)).toBe(true)
    expect(reattachesOnReturn(undefined, tab)).toBe(true)
    expect(reattachesOnReturn(failed('auth_failed'), tab)).toBe(false)
    expect(reattachesOnReturn(failed('host_key_changed'), tab)).toBe(false)
    expect(reattachesOnReturn({ state: 'ok', needs: { code: 'engine_unsafe' } }, tab)).toBe(false)
  })

  it('takes for typed what a person sends, not what the terminal answers by itself', () => {
    for (const text of ['a', 'ls\r', '\x03', '\x1b', '\x1bb', '\x1b[200~pasted\x1b[201~']) {
      expect(isTyped(text), JSON.stringify(text)).toBe(true)
    }
    for (const text of ['\x1b[I', '\x1b[O', '\x1b[<64;3;4M', '\x1b[?1;2c', '\x1b[12;4R', '\x1b]11;rgb:0/0/0\x07', '\x1bOA']) {
      expect(isTyped(text), JSON.stringify(text)).toBe(false)
    }
  })

  it('says what was typed may be unsent when it was dropped, or got no answer shortly before the cut', () => {
    const quiet = { wroteAt: 0, heardAt: 0, droppedAt: 0, now: 100000 }
    expect(mayBeUnsent(quiet)).toBe(false)
    expect(mayBeUnsent({ droppedAt: 0 })).toBe(false)
    expect(mayBeUnsent({ ...quiet, droppedAt: 5 })).toBe(true)
    expect(mayBeUnsent({ ...quiet, wroteAt: 90000, heardAt: 80000 })).toBe(true)
    expect(mayBeUnsent({ ...quiet, wroteAt: 90000, heardAt: 90050 })).toBe(false)
    expect(mayBeUnsent({ ...quiet, wroteAt: 100000 - UNSENT_WINDOW_MS - 1 })).toBe(false)
  })

  it('counts that time up to when the application was left, however late the cut is seen', () => {
    const typed = { wroteAt: 90000, heardAt: 80000, droppedAt: 0, now: 900000 }
    expect(mayBeUnsent(typed)).toBe(false)
    expect(mayBeUnsent({ ...typed, leftAt: 95000 })).toBe(true)
    expect(mayBeUnsent({ ...typed, leftAt: 90000 + UNSENT_WINDOW_MS + 1 })).toBe(false)
    expect(mayBeUnsent({ ...typed, leftAt: 10000 })).toBe(false)
  })

  it('says the machine did not answer in time when that is the failure', () => {
    expect(veilOf('lost', exitCause({ lost: false, failure: { code: 'timeout' } }), undefined).message).toBe('errors.timeout')
    expect(veilOf('failed', exitCause({ lost: true, failure: null }), failed('timeout')).message).toBe('errors.timeout')
  })

  it('never says the connection is lost for a refused opening or a terminal that ended by itself', () => {
    expect(veilOf('failed', exitCause({ lost: false, failure: { code: 'auth_failed' } }), failed('auth_failed')).message).toBe('errors.auth_failed')
    expect(veilOf('lost', exitCause({ lost: false, failure: { code: 'ssh' } }), undefined).message).toBe('errors.ssh')
    expect(veilOf('lost', exitCause({ lost: true, failure: { code: 'unreachable' } }), failed('timeout')).message).toBe('errors.unreachable')
    expect(veilOf('failed', exitCause({ lost: false, failure: null }), failed('timeout')).message).toBe('terminal.ended')
    expect(veilOf('failed', exitCause({ lost: false, failure: new Error('odd') }), undefined).message).toBe('errors.unknown')
  })

  it('attaches after an asked attempt unless the machine failed it', () => {
    for (const state of ['ok', 'busy', 'loading']) {
      expect(afterAsked({ state, error: null }, false), state).toBe(null)
    }
    expect(afterAsked(undefined, false)).toBe(null)
  })

  it('stays lost after an asked attempt that got no answer, or gives up on what trying cannot change', () => {
    expect(afterAsked(failed('unreachable'), false)).toEqual({ cause: 'unreachable', state: 'lost', retryIn: 1500 })
    expect(afterAsked(failed('auth_failed'), true)).toEqual({ cause: 'auth_failed', state: 'failed', retryIn: null })
    expect(mayPass('unreachable')).toBe(true)
    expect(mayPass('auth_failed')).toBe(false)
    expect(mayPass('')).toBe(false)
  })

  it('reattaches at once to a machine that came back, and counts that attempt', () => {
    expect(reattachPlan()).toEqual({ retryIn: 0, attempts: 1 })
  })

  it('forgets earlier attempts only after the terminal stayed attached for a while', () => {
    expect(attemptsAfter(3, 0)).toBe(3)
    expect(attemptsAfter(3, 600)).toBe(3)
    expect(attemptsAfter(3, 10000)).toBe(0)
  })

  it('pastes the path of an image only into the link that was there when it was sent', () => {
    const before = {}
    expect(stillAttached(before, before)).toBe(true)
    expect(stillAttached(before, {})).toBe(false)
    expect(stillAttached(before, null)).toBe(false)
    expect(stillAttached(null, null)).toBe(false)
  })

  it('reattaches a lost terminal when its machine comes back, and only then', () => {
    expect(reattaches('lost', 'error', 'ok')).toBe(true)
    expect(reattaches('failed', 'loading', 'ok')).toBe(true)
    expect(reattaches('lost', 'ok', 'ok')).toBe(false)
    expect(reattaches('lost', 'error', 'busy')).toBe(false)
    expect(reattaches('attached', 'error', 'ok')).toBe(false)
    expect(reattaches('reconnecting', 'error', 'ok')).toBe(false)
    expect(reattaches('ended', 'error', 'ok')).toBe(false)
  })
})
