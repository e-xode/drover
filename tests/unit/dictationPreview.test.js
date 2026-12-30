import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createDictationPreview, REDRAW_PAUSE_MS } from '../../src/panes/dictationPreview'

const CELL = { width: 8, height: 16 }

function setup({ cursorX = 2, lines = ['$ '], context = { kind: 'bash', engine: false } } = {}) {
  const shown = []
  const listeners = []
  const written = []
  const node = () => {
    const variables = {}
    const view = {
      variables,
      scrollHeight: CELL.height,
      style: { setProperty: (name, value) => (variables[name] = value) },
      setAttribute: () => {},
      remove: () => shown.splice(0),
      set textContent(value) {
        written.push(value)
        view.text = value
      }
    }
    return view
  }
  const parts = {
    '.xterm-helpers': { appendChild: (view) => shown.splice(0, 1, view) },
    '.xterm-screen': { clientWidth: 40 * CELL.width, clientHeight: 10 * CELL.height }
  }
  const buffer = {
    type: 'normal',
    viewportY: 0,
    baseY: 0,
    cursorX,
    cursorY: 0,
    getLine: (row) => ({
      translateToString: () => lines[row] ?? '',
      getCell: (column) => ({ getChars: () => lines[row]?.[column] ?? '' })
    })
  }
  const terminal = {
    cols: 40,
    rows: 10,
    options: { fontFamily: 'monospace', fontSize: 13 },
    element: { querySelector: (selector) => parts[selector], ownerDocument: { createElement: node } },
    buffer: { active: buffer },
    onRender: (listener) => {
      listeners.push(listener)
      return { dispose: () => listeners.splice(0) }
    }
  }
  const state = { context }
  const preview = createDictationPreview(terminal, { screen: () => state.context })
  return {
    preview,
    buffer,
    state,
    listeners,
    written,
    view: () => shown[0],
    render: () => listeners.forEach((listener) => listener()),
    pass: () => vi.advanceTimersByTime(REDRAW_PAUSE_MS)
  }
}

describe('the words drawn at the input while they are spoken', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it('start at the cursor', () => {
    const { preview, view } = setup()
    preview.show('run the')
    expect(view().text).toBe('run the')
    expect(view().variables).toMatchObject({ '--preview-indent': '16px', '--preview-top': '0px', '--preview-width': '320px' })
  })

  it('are set apart from what is already typed, as they will be pasted', () => {
    const { preview, view } = setup({ cursorX: 4, lines: ['$ ls'] })
    preview.show('then')
    expect(view().text).toBe(' then')
  })

  it('are redrawn at a bounded rate, with their latest correction', () => {
    const { preview, written, pass } = setup()
    preview.show('run the text')
    preview.show('run the test')
    preview.show('run the tests')
    expect(written).toEqual(['run the text'])
    pass()
    expect(written).toEqual(['run the text', 'run the tests'])
  })

  it('are not redrawn when nothing changed', () => {
    const { preview, written, render, pass } = setup()
    preview.show('run')
    pass()
    preview.show('run')
    render()
    pass()
    expect(written).toEqual(['run'])
  })

  it('leave no timer at rest, and none, nor a listener, once cleared', () => {
    const { preview, listeners, view, pass } = setup()
    expect([listeners.length, vi.getTimerCount()]).toEqual([0, 0])
    preview.show('run')
    pass()
    expect(vi.getTimerCount()).toBe(0)
    preview.show('run the')
    preview.show('run the tests')
    preview.show('')
    expect([view(), listeners.length, vi.getTimerCount()]).toEqual([undefined, 0, 0])
  })

  it('follow the cursor', () => {
    const { preview, buffer, view, render, pass } = setup()
    preview.show('run')
    pass()
    buffer.cursorY = 4
    render()
    expect(view().variables['--preview-top']).toBe('64px')
  })

  it('leave the screen as soon as the history is scrolled, and come back with the input', () => {
    const { preview, buffer, view, render, pass } = setup()
    preview.show('run')
    buffer.baseY = 3
    render()
    expect(view()).toBeUndefined()
    buffer.baseY = 0
    pass()
    render()
    expect(view().text).toBe('run')
  })

  it('are not drawn on a screen without its input, nor on a terminal that is not live', () => {
    const agent = setup({ context: { kind: 'claude' } })
    agent.preview.show('run')
    expect(agent.view()).toBeUndefined()
    const cut = setup()
    cut.preview.show('run')
    cut.state.context = null
    cut.pass()
    cut.preview.refresh()
    expect(cut.view()).toBeUndefined()
  })
})
