import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createDictationPreview, REDRAW_PAUSE_MS } from '../../src/panes/dictationPreview'

const CELL = { width: 8, height: 16 }
const ADVANCE = 7.5

const WORDS = Array.from({ length: 60 }, (_, index) => `word${index}`).join(' ')

function probe() {
  const span = {
    textContent: '',
    getBoundingClientRect: () => ({ width: span.textContent.length * ADVANCE })
  }
  return span
}

function setup({ cursorX = 2, rows = 10, lines = ['$ '], context = { kind: 'bash', engine: false } } = {}) {
  const shown = []
  const listeners = []
  const written = []
  const node = () => {
    const variables = {}
    const view = {
      variables,
      replaceChildren: () => {},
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
    '.xterm-screen': { clientWidth: 40 * CELL.width, clientHeight: rows * CELL.height }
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
    rows,
    options: { fontFamily: 'monospace', fontSize: 13 },
    element: { querySelector: (selector) => parts[selector], ownerDocument: { createElement: (name) => (name === 'span' ? probe() : node()) } },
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

  it('are set on the cells of the terminal', () => {
    const { preview, view } = setup()
    preview.show('run')
    expect(view().variables['--preview-spacing']).toBe('0.5px')
  })

  it('wrap between words, without a mark while they hold on three lines', () => {
    const { preview, view } = setup()
    preview.show(WORDS.slice(0, 90))
    const drawn = view().text.split('\n')
    expect(drawn).toHaveLength(3)
    expect(drawn.join('')).toBe(WORDS.slice(0, 90))
    expect(drawn[0].trimEnd().length).toBeLessThanOrEqual(38)
    expect(drawn.slice(1).every((line) => line.trimEnd().length <= 40)).toBe(true)
  })

  it('keep only their end on three lines when they are long, behind a mark', () => {
    const { preview, view, pass } = setup()
    preview.show(WORDS)
    const drawn = view().text.split('\n')
    expect(drawn).toHaveLength(3)
    expect(drawn[0].startsWith('… word')).toBe(true)
    expect(drawn[2].endsWith('word59')).toBe(true)
    expect(WORDS.endsWith(drawn.join('').slice(2))).toBe(true)
    expect(drawn[0].trimEnd().length).toBeLessThanOrEqual(38)
    expect(view().variables).toMatchObject({ '--preview-indent': '16px', '--preview-top': '0px' })
    preview.show(`${WORDS} and the last one`)
    pass()
    expect(view().text.endsWith('and the last one')).toBe(true)
    expect(view().text.split('\n')).toHaveLength(3)
  })

  it('end at the bottom of the screen, on three lines, from its left edge', () => {
    const { preview, buffer, view } = setup()
    buffer.cursorY = 9
    preview.show(WORDS)
    expect(view().text.split('\n')).toHaveLength(3)
    expect(view().variables).toMatchObject({ '--preview-indent': '0px', '--preview-top': '112px' })
  })

  it('take fewer lines on a screen that holds fewer', () => {
    const { preview, view } = setup({ rows: 2 })
    preview.show(WORDS)
    const drawn = view().text.split('\n')
    expect(drawn).toHaveLength(2)
    expect(drawn[1].endsWith('word59')).toBe(true)
  })

  it('cut a word longer than a line, and count two cells for a wide character', () => {
    const { preview, view, pass } = setup({ cursorX: 0, lines: [''] })
    preview.show('a'.repeat(50))
    expect(view().text).toBe(`${'a'.repeat(40)}\n${'a'.repeat(10)}`)
    preview.show('語'.repeat(25))
    pass()
    expect(view().text).toBe(`${'語'.repeat(20)}\n${'語'.repeat(5)}`)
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
