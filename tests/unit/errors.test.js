import { describe, expect, it } from 'vitest'
import { normalizeError, stopsRetrying, stopsTab } from '../../src/shared/errors'

const STOPS = [
  'auth_failed',
  'password_needed',
  'password_refused',
  'password_unavailable',
  'password_second_step',
  'password_expired',
  'host_key_changed',
  'host_key_unknown',
  'key_unknown',
  'windows_machine',
  'tmux_missing',
  'engine_unusable',
  'engine_unsafe',
  'engine_version'
]

const RETRIES = ['password_store', 'unreachable', 'ssh', 'io', 'engine_unreachable', 'engine_lost', 'engine_required', 'engine_not_lowered', 'remote_command', 'unknown']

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

  it('lets a tmux pane reconnect on a machine whose engine alone cannot be driven', () => {
    for (const code of ['engine_version', 'engine_unsafe', 'engine_unusable']) {
      expect(stopsTab({ code }, { engine: false }), code).toBe(false)
      expect(stopsTab({ code }, { engine: true }), code).toBe(true)
    }
    for (const code of ['auth_failed', 'tmux_missing', 'windows_machine']) {
      expect(stopsTab({ code }, { engine: false }), code).toBe(true)
    }
    expect(stopsTab(null, { engine: false })).toBe(false)
  })

  it('keeps the code of an engine that could not give up its rights', () => {
    expect(normalizeError({ code: 'engine_not_lowered' }).code).toBe('engine_not_lowered')
  })

  it('knows every code that stops a pane', () => {
    for (const code of STOPS) {
      expect(normalizeError({ code }).code).toBe(code)
    }
  })
})
