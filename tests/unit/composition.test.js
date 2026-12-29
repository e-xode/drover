import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createComposition, placeComposition } from '../../src/panes/composition'

function node() {
  const listeners = {}
  const classes = new Set()
  return {
    listeners,
    classes,
    style: { setProperty: vi.fn() },
    classList: { add: (name) => classes.add(name), remove: (name) => classes.delete(name) },
    addEventListener: (type, listener) => {
      listeners[type] = listener
    },
    removeEventListener: (type) => delete listeners[type]
  }
}

function setup({ coarse = true, value = '', intercept, changed } = {}) {
  const sent = []
  const textarea = { ...node(), value }
  const parts = { '.xterm-screen': node(), '.xterm-helpers': node(), '.composition-view': node() }
  const terminal = {
    textarea,
    element: { querySelector: (selector) => parts[selector] },
    onRender: () => ({ dispose: vi.fn() }),
    input: (text) => sent.push(text),
    blur: vi.fn(() => textarea.listeners.blur?.()),
    focus: vi.fn()
  }
  const composition = createComposition(terminal, { coarse, intercept, changed })
  const fire = (type) => textarea.listeners[type]?.()
  const dictate = (text) => {
    fire('compositionstart')
    textarea.value += text
    fire('input')
  }
  return { sent, textarea, terminal, composition, fire, dictate }
}

describe('where the composed text is shown', () => {
  const rows = (perIndent) => (indent) => (indent ? perIndent[0] : perIndent[1])

  it('starts at the cursor when there is room below', () => {
    expect(placeComposition({ left: 80, top: 100, screenHeight: 600 }, rows([60, 40]))).toEqual({ indent: 80, top: 100 })
  })

  it('moves up from the left edge when it would leave the screen', () => {
    expect(placeComposition({ left: 80, top: 580, screenHeight: 600 }, rows([60, 40]))).toEqual({ indent: 0, top: 560 })
  })

  it('starts at the top when it is as tall as the screen', () => {
    expect(placeComposition({ left: 80, top: 580, screenHeight: 600 }, rows([600, 600]))).toEqual({ indent: 0, top: 0 })
  })
})

describe('composed text and a key of the key bar', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it('sends the text once before the key, when the tap moves the focus', () => {
    const { sent, textarea, composition, fire, dictate } = setup({ value: 'kept' })
    dictate('bonjour tout le monde')
    fire('blur')
    composition.finish()
    expect(sent).toEqual(['bonjour tout le monde'])
    expect(textarea.value).toBe('kept')
  })

  it('sends the text and lets go of the keyboard when the focus did not move', () => {
    const { sent, terminal, composition, dictate } = setup()
    dictate('bonjour')
    composition.finish()
    expect(sent).toEqual(['bonjour'])
    expect(terminal.blur).toHaveBeenCalledOnce()
  })

  it('sends nothing again after the composition ended by itself', () => {
    const { sent, terminal, composition, fire, dictate } = setup()
    dictate('bonjour')
    fire('compositionend')
    vi.runAllTimers()
    fire('blur')
    composition.finish()
    expect(sent).toEqual([])
    expect(terminal.blur).not.toHaveBeenCalled()
  })

  it('leaves a blur to the terminal without a touch screen', () => {
    const { sent, fire, dictate } = setup({ coarse: false })
    dictate('bonjour')
    fire('blur')
    expect(sent).toEqual([])
  })

  it('stops listening once disposed', () => {
    const { textarea, composition } = setup()
    composition.dispose()
    expect(Object.keys(textarea.listeners)).toEqual([])
  })
})

describe('composed text and an armed Ctrl', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it('gives the first letter at once and drops it from the composition', () => {
    const intercept = vi.fn(() => true)
    const { sent, textarea, terminal, composition, dictate } = setup({ value: 'kept', intercept })
    dictate('c')
    expect(intercept).toHaveBeenCalledExactlyOnceWith('c')
    expect(textarea.value).toBe('kept')
    vi.runAllTimers()
    expect(terminal.blur).toHaveBeenCalledOnce()
    expect(terminal.focus).toHaveBeenCalledOnce()
    composition.finish()
    expect(sent).toEqual([])
  })

  it('leaves the composition alone otherwise', () => {
    const { sent, textarea, terminal, composition, dictate } = setup({ intercept: () => false })
    dictate('bonjour')
    vi.runAllTimers()
    expect(textarea.value).toBe('bonjour')
    expect(terminal.focus).not.toHaveBeenCalled()
    composition.finish()
    expect(sent).toEqual(['bonjour'])
  })
})

describe('how long the word being composed is', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it('is told as it changes, and is nothing once it ends', () => {
    const changed = vi.fn()
    const { composition, fire, dictate } = setup({ value: 'kept', changed })
    expect(composition.composed()).toBe(0)
    dictate('bonjour')
    expect(composition.composed()).toBe(7)
    expect(changed).toHaveBeenCalledOnce()
    fire('compositionend')
    expect(composition.composed()).toBe(0)
    expect(changed).toHaveBeenCalledTimes(2)
  })
})

describe('a frame outside a composition', () => {
  it('reads nothing of the screen', () => {
    let rendered = null
    const read = vi.fn(() => 0)
    const screen = Object.defineProperties(node(), { clientWidth: { get: read }, clientHeight: { get: read } })
    const parts = { '.xterm-screen': screen, '.xterm-helpers': node(), '.composition-view': node() }
    createComposition(
      {
        textarea: { ...node(), value: '' },
        element: { querySelector: (selector) => parts[selector] },
        onRender: (listener) => {
          rendered = listener
          return { dispose: vi.fn() }
        }
      },
      { coarse: true }
    )
    rendered()
    expect(read).not.toHaveBeenCalled()
  })
})
