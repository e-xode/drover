import { ref } from 'vue'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { lineState } from '../../src/shared/lineState'
import { createHeld } from '../../src/shared/useHeld'

describe('what the input line shows for a tab', () => {
  it('follows the states of an agent only', () => {
    expect(lineState({ kind: 'claude', state: { name: 'working' } })).toBe('working')
    expect(lineState({ kind: 'opencode', state: { name: 'waiting' } })).toBe('waiting')
    expect(lineState({ kind: 'claude', state: { name: 'done' } })).toBeNull()
    expect(lineState({ kind: 'claude', state: null })).toBeNull()
    expect(lineState({ kind: 'bash', state: { name: 'waiting' } })).toBeNull()
    expect(lineState(undefined)).toBeNull()
  })
})

describe('what holds the line as it is', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  function setup() {
    const listeners = {}
    const target = {
      innerHeight: 700,
      activeElement: null,
      addEventListener: (type, listener) => (listeners[type] = listener),
      removeEventListener: (type) => delete listeners[type]
    }
    const finger = ref(false)
    const keyboard = ref(false)
    const dispose = createHeld({ view: target, page: target, finger, keyboard })
    return { listeners, target, finger, keyboard, dispose }
  }

  const field = (inputMode = '') => ({ matches: () => true, inputMode })

  it('is a finger down, until just after it lifts', () => {
    const { listeners, finger } = setup()
    listeners.touchstart()
    expect(finger.value).toBe(true)
    listeners.touchend({ touches: [] })
    expect(finger.value).toBe(true)
    vi.runAllTimers()
    expect(finger.value).toBe(false)
  })

  it('is an open keyboard, closed again when the screen gets its height back', () => {
    const { listeners, target, keyboard, dispose } = setup()
    listeners.focusin({ target: field('none') })
    expect(keyboard.value).toBe(false)
    listeners.focusin({ target: field() })
    expect(keyboard.value).toBe(true)
    target.innerHeight = 400
    target.activeElement = field()
    listeners.resize()
    expect(keyboard.value).toBe(true)
    target.innerHeight = 700
    listeners.resize()
    expect(keyboard.value).toBe(false)
    dispose()
    expect(Object.keys(listeners)).toEqual([])
  })
})
