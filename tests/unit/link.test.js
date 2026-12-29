import { describe, expect, it } from 'vitest'
import { afterAsked, afterExit, attemptsAfter, exitCause, isOffline, mayPass, openingState, reattachPlan, reattaches, retriesAlone, retryDelay, stillAttached, veilOf } from '../../src/shared/link'

function failed(code) {
  return { state: 'error', error: { code, message: '' } }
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

  it('is offline in the column only where a session can carry the message', () => {
    const sessions = [{ name: 'api' }]
    expect(isOffline(failed('timeout'), sessions)).toBe(true)
    expect(isOffline({ state: 'loading', error: { code: 'link_lost' } }, sessions)).toBe(true)
    expect(isOffline(failed('timeout'), [])).toBe(false)
    expect(isOffline(failed('auth_failed'), sessions)).toBe(false)
    expect(isOffline(failed('host_key_changed'), sessions)).toBe(false)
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
    expect(veilOf('connecting', 'timeout', 'timeout')).toBe(null)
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
    expect(veilOf('attached', 'link_lost', 'timeout')).toBe(null)
  })

  it('veils a lost terminal, with the button off while it reconnects', () => {
    const cause = exitCause({ lost: true, failure: null })
    expect(veilOf('lost', cause, 'link_lost')).toEqual({ message: 'errors.link_lost', retrying: false })
    expect(veilOf('reconnecting', cause, undefined)).toEqual({ message: 'errors.link_lost', retrying: true })
  })

  it('says the machine did not answer in time when that is the failure', () => {
    expect(veilOf('lost', exitCause({ lost: false, failure: { code: 'timeout' } }), undefined).message).toBe('errors.timeout')
    expect(veilOf('failed', exitCause({ lost: true, failure: null }), 'timeout').message).toBe('errors.timeout')
  })

  it('never says the connection is lost for a refused opening or a terminal that ended by itself', () => {
    expect(veilOf('failed', exitCause({ lost: false, failure: { code: 'auth_failed' } }), 'auth_failed').message).toBe('errors.auth_failed')
    expect(veilOf('lost', exitCause({ lost: false, failure: { code: 'ssh' } }), undefined).message).toBe('errors.ssh')
    expect(veilOf('lost', exitCause({ lost: true, failure: { code: 'unreachable' } }), 'timeout').message).toBe('errors.unreachable')
    expect(veilOf('failed', exitCause({ lost: false, failure: null }), 'timeout').message).toBe('terminal.ended')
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

  it('waits the first delay before it reattaches to a machine that came back, and counts that attempt', () => {
    expect(reattachPlan()).toEqual({ retryIn: 1500, attempts: 1 })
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
