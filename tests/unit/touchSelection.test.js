import { describe, expect, it, vi } from 'vitest'
import { createHeldOutput } from '../../src/panes/heldOutput'
import { createPasteGate } from '../../src/panes/promptWatcher'
import { createTouchSelection } from '../../src/panes/touchSelection'

const COLS = 20
const ROWS = 5
const CELL = { width: 10, height: 20 }

function emitter() {
  const listeners = new Set()
  return {
    on: (listener) => {
      listeners.add(listener)
      return { dispose: () => listeners.delete(listener) }
    },
    fire: () => [...listeners].forEach((listener) => listener()),
    size: () => listeners.size
  }
}

function setup({ lines = ['alpha beta gamma', 'second line here'], buffer = 'normal', mouse = 'none', viewportY = 0 } = {}) {
  const events = { render: emitter(), selection: emitter(), resize: emitter(), parsed: emitter() }
  const written = []
  const parsing = []
  const active = { type: buffer, viewportY, baseY: viewportY }
  let range = null
  const text = () => lines.map((line) => line.padEnd(COLS)).join('')
  active.getLine = (y) => {
    const line = (lines[y - viewportY] ?? '').padEnd(COLS)
    return {
      isWrapped: false,
      translateToString: () => line.trimEnd(),
      getCell: (x) => ({ getChars: () => line[x].trim(), getWidth: () => 1 })
    }
  }
  const terminal = {
    cols: COLS,
    rows: ROWS,
    modes: { mouseTrackingMode: mouse },
    buffer: { active },
    element: { querySelector: () => ({ getBoundingClientRect: () => ({ left: 0, top: 0, bottom: ROWS * CELL.height, width: COLS * CELL.width, height: ROWS * CELL.height }) }) },
    write(data, done) {
      if (data !== '') {
        written.push(data)
      }
      if (done) {
        parsing.push(done)
      }
    },
    select(column, row, length) {
      range = { from: (row - viewportY) * COLS + column, length }
      events.selection.fire()
    },
    clearSelection() {
      range = null
      events.selection.fire()
    },
    hasSelection: () => range !== null,
    getSelection: () => (range ? text().slice(range.from, range.from + range.length) : ''),
    scrollLines: vi.fn((rows) => {
      active.viewportY += rows
    }),
    onRender: events.render.on,
    onSelectionChange: events.selection.on,
    onResize: events.resize.on,
    onWriteParsed: events.parsed.on
  }
  const listeners = new Map()
  const surface = {
    addEventListener: (type, listener) => listeners.set(type, listener),
    removeEventListener: (type) => listeners.delete(type)
  }
  const views = []
  const pressed = vi.fn()
  const caughtUp = vi.fn()
  const held = createHeldOutput(terminal, { overflowed: () => selection.end(), caughtUp })
  const selection = createTouchSelection(terminal, {
    surface,
    frame: { getBoundingClientRect: () => ({ left: 0, top: 0, width: COLS * CELL.width, height: ROWS * CELL.height }) },
    output: held,
    changed: (view) => views.push(view),
    pressed
  })
  const parse = () => parsing.splice(0).forEach((done) => done())
  const centre = (column, row) => ({ clientX: column * CELL.width + 5, clientY: row * CELL.height + 10 })
  const touch = (column, row, at = centre(column, row)) => ({ touches: [{ identifier: 1, ...at }], preventDefault: vi.fn() })
  const emit = (type, event) => {
    listeners.get(type)?.(event)
    return event
  }
  const contextmenu = (column, row, pointerType = 'touch') =>
    emit('contextmenu', { pointerType, ...centre(column, row), preventDefault: vi.fn(), stopPropagation: vi.fn() })
  const longPress = (column, row) => {
    emit('touchstart', touch(column, row))
    const event = contextmenu(column, row)
    parse()
    return event
  }
  const lift = () => emit('touchend', { touches: [], preventDefault: vi.fn() })
  const view = () => views.at(-1)
  return { selection, terminal, held, events, listeners, written, views, view, pressed, caughtUp, parse, emit, touch, contextmenu, longPress, lift, centre, lines }
}

describe('touch selection', () => {
  it('leaves a context menu that no finger asked for', () => {
    const { contextmenu, selection, pressed } = setup()
    const event = contextmenu(1, 0, 'mouse')
    expect(event.preventDefault).not.toHaveBeenCalled()
    expect(selection.isOpen()).toBe(false)
    expect(pressed).not.toHaveBeenCalled()
  })

  it('selects the word under a long press, kept from the terminal', () => {
    const { longPress, lift, selection, view, pressed } = setup()
    const event = longPress(7, 0)
    expect(event.preventDefault).toHaveBeenCalled()
    expect(event.stopPropagation).toHaveBeenCalled()
    expect(pressed).toHaveBeenCalled()
    expect(selection.text()).toBe('beta')
    expect(view()).toMatchObject({ pasteOnly: false, start: { x: 60, y: 20 }, end: { x: 100, y: 20 } })
    expect(lift().preventDefault).toHaveBeenCalled()
    expect(selection.isOpen()).toBe(true)
  })

  it('holds what arrives while it is open and writes it when it closes', () => {
    const { longPress, held, written, selection, parse, view } = setup()
    longPress(1, 0)
    held.write('later')
    expect(written).toEqual([])
    selection.end()
    parse()
    expect(written).toEqual(['later'])
    expect(view()).toBeNull()
  })

  it('offers Paste only on a blank, without holding the output', () => {
    const { longPress, held, written, selection, view } = setup()
    longPress(5, 0)
    held.write('later')
    expect(view()).toMatchObject({ pasteOnly: true, start: null, end: null, center: 55 })
    expect(written).toEqual(['later'])
    expect(selection.isOpen()).toBe(true)
  })

  it('stretches as the finger that pressed goes on', () => {
    const { longPress, emit, touch, lift, selection } = setup()
    longPress(7, 0)
    emit('touchmove', touch(12, 0))
    expect(selection.text()).toBe('beta ga')
    emit('touchmove', touch(1, 0))
    expect(selection.text()).toBe('lpha beta')
    lift()
    expect(selection.isOpen()).toBe(true)
  })

  it('moves the end that is dragged, past the other one too', () => {
    const { longPress, lift, selection, centre } = setup()
    longPress(7, 0)
    lift()
    selection.grab('end', centre(9, 0).clientX, centre(9, 0).clientY + 25)
    selection.drag(centre(12, 0).clientX, centre(12, 0).clientY + 25)
    expect(selection.text()).toBe('beta ga')
    selection.drag(centre(2, 0).clientX, centre(2, 0).clientY + 25)
    expect(selection.text()).toBe('pha b')
    selection.drop()
    selection.drag(0, 0)
    expect(selection.text()).toBe('pha b')
  })

  it('scrolls one row a move past the edge, in the normal buffer only', () => {
    for (const [buffer, mouse, scrolled] of [['normal', 'none', 2], ['alternate', 'none', 0], ['normal', 'vt200', 0]]) {
      const { longPress, lift, selection, terminal, centre } = setup({ buffer, mouse, viewportY: 3 })
      longPress(7, 0)
      lift()
      selection.grab('start', centre(6, 0).clientX, centre(6, 0).clientY)
      selection.drag(5, -30)
      selection.drag(5, -30)
      expect(terminal.scrollLines).toHaveBeenCalledTimes(scrolled)
    }
  })

  it('closes on a tap elsewhere, which then makes no click', () => {
    const { longPress, lift, emit, touch, selection } = setup()
    longPress(7, 0)
    lift()
    emit('touchstart', touch(2, 3))
    expect(selection.isOpen()).toBe(true)
    expect(lift().preventDefault).toHaveBeenCalled()
    expect(selection.isOpen()).toBe(false)
  })

  it('stays open while a finger scrolls the normal buffer', () => {
    const { longPress, lift, emit, touch, selection } = setup()
    longPress(7, 0)
    lift()
    emit('touchstart', touch(2, 3))
    emit('touchmove', touch(2, 1))
    expect(lift().preventDefault).not.toHaveBeenCalled()
    expect(selection.isOpen()).toBe(true)
  })

  it.each([
    ['the alternate screen', { buffer: 'alternate' }],
    ['a program that follows the mouse', { mouse: 'vt200' }]
  ])('closes as soon as a finger lands elsewhere on %s', (_, screen) => {
    const { longPress, lift, emit, touch, selection } = setup(screen)
    longPress(7, 0)
    lift()
    emit('touchstart', touch(2, 3))
    expect(selection.isOpen()).toBe(false)
    expect(lift().preventDefault).toHaveBeenCalled()
  })

  it('closes when the terminal clears the selection or changes size', () => {
    for (const close of [({ terminal }) => terminal.clearSelection(), ({ events }) => events.resize.fire()]) {
      const made = setup()
      made.longPress(7, 0)
      close(made)
      expect(made.selection.isOpen()).toBe(false)
      expect(made.view()).toBeNull()
    }
  })

  it('reads nothing when it was closed before the queued output was parsed', () => {
    const { contextmenu, selection, parse, views } = setup()
    contextmenu(7, 0)
    selection.end()
    parse()
    expect(views).toEqual([null])
    expect(selection.isOpen()).toBe(false)
  })

  it('listens to the terminal only while open, and to nothing once disposed', () => {
    const { longPress, selection, events, listeners } = setup()
    expect(events.render.size() + events.selection.size() + events.resize.size()).toBe(0)
    longPress(7, 0)
    expect(events.render.size()).toBe(1)
    selection.dispose()
    expect(events.render.size() + events.selection.size() + events.resize.size()).toBe(0)
    expect(listeners.size).toBe(0)
  })

  it('keeps a dictation made meanwhile and lets it in once, after the held output', async () => {
    const made = setup({ lines: ['$ ready'] })
    const delivered = []
    let waiting = false
    const gate = createPasteGate(made.terminal, {
      screen: () => ({ kind: 'bash', engine: false, drawn: !made.held.behind() }),
      blocked: (reason) => {
        if (!reason && waiting) {
          delivered.push('words')
        }
        waiting = Boolean(reason)
      }
    })
    made.caughtUp.mockImplementation(() => gate.look())
    made.longPress(3, 0)
    expect(gate.lets()).toBe(false)
    made.events.render.fire()
    expect(delivered).toEqual([])
    made.selection.end()
    expect(delivered).toEqual([])
    made.parse()
    await null
    made.events.parsed.fire()
    expect(delivered).toEqual(['words'])
  })
})
