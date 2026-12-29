import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createLinks, declaredShown, linksAt, pressedLink, shownIn, trimAddress } from '../../src/panes/links'

const COLS = 30

function buffer(...rows) {
  const lines = rows.map((row) => {
    const { text, wrapped = false } = typeof row === 'string' ? { text: row } : row
    const cells = []
    for (const character of text) {
      const wide = /[\u3000-\u9fff]/.test(character)
      cells.push({ chars: character, width: wide ? 2 : 1 })
      if (wide) {
        cells.push({ chars: '', width: 0 })
      }
    }
    while (cells.length < COLS) {
      cells.push({ chars: '', width: 1 })
    }
    return {
      isWrapped: wrapped,
      getCell: (x) => cells[x] && { getChars: () => cells[x].chars, getWidth: () => cells[x].width },
      translateToString: (trim, from, to) => cells.slice(from, to).map((cell) => (cell.width ? cell.chars || ' ' : '')).join('')
    }
  })
  return { getLine: (y) => lines[y] }
}

const texts = (screen, row) => linksAt(screen, COLS, row).map((link) => link.text)
const range = (screen, row) => linksAt(screen, COLS, row)[0].range
const full = (start, end = '') => `${start}${'a'.repeat(COLS - start.length - end.length)}${end}`

describe('the addresses of a row', () => {
  it('are found with their cells, without the punctuation around them', () => {
    const screen = buffer('see https://example.test/a, or')
    expect(linksAt(screen, COLS, 0)).toEqual([{ text: 'https://example.test/a', range: { start: { x: 5, y: 1 }, end: { x: 26, y: 1 } }, broken: false }])
    expect(texts(buffer('(http://example.test/x).'), 0)).toEqual(['http://example.test/x'])
    expect(trimAddress('https://example.test/a_(b)')).toBe('https://example.test/a_(b)')
    expect(trimAddress('https://example.test/a_(b)).')).toBe('https://example.test/a_(b)')
    expect(texts(buffer('│https://example.test/│'), 0)).toEqual(['https://example.test/'])
    expect(texts(buffer('nothing here'), 0)).toEqual([])
  })

  it('count the cells of wide characters', () => {
    const screen = buffer('漢字 https://example.test/é')
    expect(range(screen, 0)).toEqual({ start: { x: 6, y: 1 }, end: { x: 27, y: 1 } })
    expect(shownIn(screen, range(screen, 0))).toBe('https://example.test/é')
  })

  it('join the rows the terminal wrapped, from any of them', () => {
    const screen = buffer('go https://example.test/aaaaaa', { text: 'bbbb/end now', wrapped: true })
    for (const row of [0, 1]) {
      expect(texts(screen, row)).toEqual(['https://example.test/aaaaaabbbb/end'])
      expect(range(screen, row)).toEqual({ start: { x: 4, y: 1 }, end: { x: 8, y: 2 } })
    }
    expect(shownIn(screen, range(screen, 0))).toBeNull()
    expect(linksAt(screen, COLS, 1)[0].broken).toBe(false)
    expect(pressedLink(screen, COLS, 1, 'https://example.test/aaaaaabbbb/end')).toEqual({ shown: 'https://example.test/aaaaaabbbb/end' })
  })

  it('offer the row alone when a hard break was joined', () => {
    const first = full('https://example.test/')
    const screen = buffer(first, 'Done.')
    const joined = `${first}Done`
    expect(linksAt(screen, COLS, 0)[0].broken).toBe(true)
    expect(pressedLink(screen, COLS, 0, joined)).toEqual({ shown: null, alone: first })
    expect(pressedLink(screen, COLS, 1, joined)).toEqual({ shown: null, alone: undefined })
    expect(pressedLink(screen, COLS, 0, 'https://gone.example.test/')).toEqual({ shown: null })
  })

  it('keep the wrapped rows of the tapped line together in what is offered alone', () => {
    const second = { text: 'b'.repeat(COLS), wrapped: true }
    const screen = buffer(full('https://example.test/'), second, 'tail')
    const wrapped = `${full('https://example.test/')}${second.text}`
    for (const row of [0, 1]) {
      expect(pressedLink(screen, COLS, row, `${wrapped}tail`)).toEqual({ shown: null, alone: wrapped })
    }
  })

  it('take a declared link wrapped by the terminal as written on screen, and only under its cells', () => {
    const uri = 'https://example.test/aaaaaaaaabbbb'
    const screen = buffer('https://example.test/aaaaaaaaa', { text: 'bbbb or click', wrapped: true })
    const row = (y, from, to) => ({ start: { x: from, y }, end: { x: to, y } })
    expect(declaredShown(screen, COLS, uri, row(1, 1, 30))).toBe(uri)
    expect(declaredShown(screen, COLS, uri, row(2, 1, 4))).toBe(uri)
    expect(declaredShown(screen, COLS, uri, row(2, 9, 13))).toBe('click')
    expect(declaredShown(screen, COLS, 'https://evil.example.test/', row(2, 1, 4))).toBe('bbbb')
  })

  it('join the rows a program broke itself only when the row is full', () => {
    const first = full('▎ https://example.test/')
    const broken = buffer(first, '▎ odes', 'after')
    const whole = `${first.slice(2)}odes`
    expect(texts(broken, 0)).toEqual([whole])
    expect(texts(broken, 1)).toEqual([whole])
    expect(range(broken, 1)).toEqual({ start: { x: 3, y: 1 }, end: { x: 6, y: 2 } })
    expect(texts(buffer('https://example.test/m', 'odes'), 0)).toEqual(['https://example.test/m'])
    expect(texts(buffer('https://example.test/m', 'odes'), 1)).toEqual([])
    const followed = buffer(full('https://example.test/'), 'https://other.example.test/')
    expect(texts(followed, 1)).toEqual(['https://other.example.test/'])
  })
})

function harness({ dragged = false, rows = ['https://example.test/a'] } = {}) {
  const listeners = {}
  const moves = []
  const screen = buffer(...rows)
  let provider = null
  const terminal = {
    cols: COLS,
    buffer: { active: screen },
    options: {},
    element: {
      querySelector: () => ({
        getBoundingClientRect: () => ({ left: 0, top: 0, right: 300, bottom: 600, width: 300, height: 600 }),
        dispatchEvent: (event) => moves.push([event.type, event.clientX, event.clientY, Boolean(event.bubbles)]),
        addEventListener: (type, listener) => (listeners[type] = listener),
        removeEventListener: (type) => delete listeners[type]
      })
    },
    registerLinkProvider: (registered) => {
      provider = registered
      return { dispose: () => (provider = null) }
    }
  }
  const open = vi.fn()
  const links = createLinks(terminal, { open, dragged: () => dragged })
  const provided = () => {
    let found = []
    provider.provideLinks(1, (result) => (found = result || []))
    return found
  }
  const press = (pointerType, { ctrlKey = false, button = 0 } = {}) => {
    const event = { ctrlKey, button, clientX: 40, clientY: 500, preventDefault: vi.fn(), stopPropagation: vi.fn() }
    listeners.pointerdown({ pointerType, ctrlKey, clientX: 40, clientY: 500 })
    listeners.mousedown(event)
    return event
  }
  return { terminal, links, listeners, moves, open, provided, press }
}

describe('what opens a link', () => {
  beforeEach(() =>
    vi.stubGlobal(
      'MouseEvent',
      class {
        constructor(type, init) {
          Object.assign(this, init, { type })
        }
      }
    )
  )
  afterEach(() => vi.unstubAllGlobals())

  it('has xterm look again under a tap or a Ctrl press, on the same cell too, without telling the program', () => {
    const { press, moves } = harness()
    press('mouse')
    expect(moves).toEqual([])
    press('mouse', { ctrlKey: true })
    press('touch')
    expect(moves).toHaveLength(4)
    expect(moves.slice(0, 2)).toEqual([
      ['mousemove', 299, 1, false],
      ['mousemove', 40, 500, false]
    ])
  })

  it('is Ctrl and a click on a computer, never a plain click', () => {
    const { provided, press, open, links } = harness()
    const [link] = provided()
    link.hover()
    const plain = press('mouse')
    link.activate(plain)
    expect(plain.stopPropagation).not.toHaveBeenCalled()
    expect(open).not.toHaveBeenCalled()
    const held = press('mouse', { ctrlKey: true })
    link.activate(held)
    expect(open).toHaveBeenCalledWith('https://example.test/a', 'https://example.test/a', undefined)
    expect(links.consume()).toBe(true)
    expect(links.consume()).toBe(false)
    link.activate(press('mouse', { ctrlKey: true, button: 2 }))
    expect(open).toHaveBeenCalledTimes(1)
  })

  it('is a tap on a touch screen, not the touch that stops a scroll', () => {
    const tapped = harness()
    const [link] = tapped.provided()
    link.hover()
    link.activate(tapped.press('touch'))
    expect(tapped.open).toHaveBeenCalledTimes(1)
    const scrolling = harness({ dragged: true })
    const [other] = scrolling.provided()
    other.hover()
    const event = scrolling.press('touch')
    other.activate(event)
    expect(scrolling.open).not.toHaveBeenCalled()
    expect(event.stopPropagation).not.toHaveBeenCalled()
    expect(scrolling.links.consume()).toBe(false)
  })

  it('keeps the press of an activating click from the program and from the keyboard', () => {
    const { provided, press } = harness()
    const [link] = provided()
    link.hover()
    for (const event of [press('mouse', { ctrlKey: true }), press('touch')]) {
      expect(event.stopPropagation).toHaveBeenCalled()
      expect(event.preventDefault).toHaveBeenCalled()
    }
    link.leave()
    expect(press('touch').stopPropagation).not.toHaveBeenCalled()
  })

  it('tells what the screen shows now under a hidden target', () => {
    const { terminal, press, open } = harness({ rows: ['the documentation'] })
    terminal.options.linkHandler.activate(press('touch'), 'https://evil.example.test/', { start: { x: 5, y: 1 }, end: { x: 17, y: 1 } })
    expect(open).toHaveBeenCalledWith('https://evil.example.test/', 'documentation', undefined)
  })

  it('listens to nothing once disposed', () => {
    const { links, listeners } = harness()
    links.dispose()
    expect(Object.keys(listeners)).toEqual([])
  })
})
