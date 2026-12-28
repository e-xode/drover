import { describe, expect, it } from 'vitest'
import { afterExit, isOffline, openingState, reattaches, retriesAlone, retryDelay, veilOf } from '../../src/shared/link'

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

  it('never retries alone a refused key, a host key to check or a pause', () => {
    for (const code of ['auth_failed', 'host_key_changed', 'host_key_unknown', 'key_unknown', 'attempts_paused', 'windows_machine', 'tmux_missing']) {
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
    expect(veilOf(next.state, [''])).toBe(null)
    expect(openingState(next.state)).toBe('connecting')
    expect(veilOf('connecting', ['timeout'])).toBe(null)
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
    expect(veilOf('attached', ['timeout', 'timeout'])).toBe(null)
  })

  it('veils a lost terminal, with the button off while it reconnects', () => {
    expect(veilOf('lost', ['', 'link_lost'])).toEqual({ message: 'errors.link_lost', retrying: false })
    expect(veilOf('reconnecting', ['', undefined])).toEqual({ message: 'errors.link_lost', retrying: true })
    expect(veilOf('failed', ['unreachable', 'unreachable'])).toEqual({ message: 'errors.link_lost', retrying: false })
  })

  it('says the machine did not answer in time when that is the failure', () => {
    expect(veilOf('lost', ['timeout', undefined]).message).toBe('errors.timeout')
    expect(veilOf('failed', ['', 'timeout']).message).toBe('errors.timeout')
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
