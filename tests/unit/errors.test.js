import { describe, expect, it } from 'vitest'
import { normalizeError, stopsRetrying } from '../../src/shared/errors'

const STOPS = [
  'auth_failed',
  'attempts_paused',
  'windows_machine',
  'tmux_missing',
  'engine_unusable',
  'engine_unsafe',
  'engine_version'
]

const RETRIES = ['unreachable', 'ssh', 'io', 'engine_unreachable', 'remote_command', 'unknown']

describe('errors', () => {
  it('stops a pane from reconnecting on what another attempt cannot change', () => {
    for (const code of STOPS) {
      expect(stopsRetrying({ code, message: '' }), code).toBe(true)
    }
  })

  it('lets a pane reconnect after a failure that may pass', () => {
    for (const code of RETRIES) {
      expect(stopsRetrying({ code, message: '' }), code).toBe(false)
    }
    expect(stopsRetrying(null)).toBe(false)
    expect(stopsRetrying(new Error('lost'))).toBe(false)
  })

  it('knows every code that stops a pane', () => {
    for (const code of STOPS) {
      expect(normalizeError({ code }).code).toBe(code)
    }
  })
})
