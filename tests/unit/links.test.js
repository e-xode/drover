import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { isConcealed } from '../../src/panes/concealed'
import { createLinks, declaredShown, linksAt, pressedLink, shownIn, trimAddress } from '../../src/panes/links'

const COLS = 30

const PLAIN = { invisible: 0, inverse: 0, bold: 0, fg: null, bg: null }

function colour(value, side) {
  return {
    [`is${side}RGB`]: () => value?.rgb !== undefined,
    [`is${side}Palette`]: () => value?.index !== undefined,
    [`get${side}Color`]: () => value?.rgb ?? value?.index ?? 0
  }
}

function cellOf({ chars, width, style = PLAIN }) {
  const { invisible, inverse, bold, fg, bg } = { ...PLAIN, ...style }
  return {
    getChars: () => chars,
    getWidth: () => width,
    isInvisible: () => invisible,
    isInverse: () => inverse,
    isBold: () => bold,
    ...colour(fg, 'Fg'),
    ...colour(bg, 'Bg')
  }
}

function buffer(...rows) {
  const lines = rows.map((row) => {
    const { text, wrapped = false, styled = [] } = typeof row === 'string' ? { text: row } : row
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
      getCell: (x) => cells[x] && cellOf({ ...cells[x], style: styled.find(({ from, to = COLS }) => x >= from && x < to) }),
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
    expect(linksAt(screen, COLS, 0)).toEqual([{ text: 'https://example.test/a', range: { start: { x: 5, y: 1 }, end: { x: 26, y: 1 } }, broken: false, whole: true }])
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
    expect(declaredShown(screen, COLS, 'https://evil.example.test/', row(2, 1, 4))).toBeNull()
  })

  const HIDDEN = [
    ['concealed', { invisible: 1 }],
    ['written in the background colour', { fg: { rgb: 0x101010 } }],
    ['one shade off the background', { fg: { rgb: 0x111111 } }],
    ['painted like its own cell', { fg: { index: 1 }, bg: { index: 1 } }],
    ['inverse on the same colour', { inverse: 1, fg: { index: 2 }, bg: { rgb: 0x00ff00 } }],
    ['in the palette black of a black screen', { fg: { index: 0 } }],
    ['in the colour cube on the same RGB', { fg: { index: 196 }, bg: { rgb: 0xff0000 } }],
    ['in a grey on the same RGB', { fg: { index: 232 }, bg: { rgb: 0x080808 } }],
    ['bold, shown bright like its cell', { bold: 1, fg: { index: 1 }, bg: { index: 9 } }]
  ]
  const THEME = { foreground: '#eeeeee', background: '#101010', black: '#101010', red: '#aa0000', green: '#00FF00', brightRed: '#ff5555' }
  const hidden = (cell) => isConcealed(cell, THEME)

  it.each(HIDDEN)('do not take as shown an address with cells %s', (name, style) => {
    const uri = 'https://a.example.test/x'
    const suffix = buffer({ text: uri, styled: [{ from: 14, ...style }] })
    const full = buffer({ text: uri, styled: [{ from: 0, ...style }] })
    for (const screen of [suffix, full]) {
      expect(linksAt(screen, COLS, 0, { hidden })[0].whole).toBe(false)
      expect(pressedLink(screen, COLS, 0, uri, hidden)).toEqual({ shown: null })
      expect(declaredShown(screen, COLS, uri, { start: { x: 1, y: 1 }, end: { x: uri.length, y: 1 } }, hidden)).toBeNull()
    }
  })

  it('take as shown an address in visible colours, whatever surrounds it', () => {
    const uri = 'https://a.example.test/x'
    for (const style of [{}, { inverse: 1 }, { fg: { index: 1 } }, { bold: 1, fg: { index: 1 } }, { fg: { index: 0 }, bg: { index: 1 } }]) {
      const screen = buffer({ text: uri, styled: [{ from: 0, ...style }] })
      expect(pressedLink(screen, COLS, 0, uri, hidden)).toEqual({ shown: uri })
    }
    const beside = buffer({ text: `${uri} no`, styled: [{ from: uri.length, invisible: 1 }] })
    expect(pressedLink(beside, COLS, 0, uri, hidden)).toEqual({ shown: uri })
  })

  it('do not take as shown an address longer than the rows that are joined', () => {
    const rows = [full('https://example.test/'), ...Array.from({ length: 40 }, () => ({ text: 'b'.repeat(COLS), wrapped: true }))]
    const screen = buffer(...rows)
    const [link] = linksAt(screen, COLS, 0)
    expect(link.text.length).toBeLessThan(rows.length * COLS)
    expect(link.whole).toBe(false)
    expect(pressedLink(screen, COLS, 0, link.text)).toEqual({ shown: null })
  })

  it('do not take as shown a declared link laid over a part of a longer address', () => {
    const screen = buffer('https://a.example.test/?u=https://b.example.test/')
    const row = (from, to) => ({ start: { x: from, y: 1 }, end: { x: to, y: 1 } })
    expect(declaredShown(screen, COLS, 'https://b.example.test/', row(27, 49))).toBeNull()
    expect(declaredShown(screen, COLS, 'https://a.example.test/', row(1, 23))).toBeNull()
  })

  it('do not take as shown what may have started above the top of the screen', () => {
    const tail = 'to=https://other.test/'
    expect(pressedLink(buffer(tail), COLS, 0, 'https://other.test/')).toEqual({ shown: null })
    expect(pressedLink(buffer('  https://other.test/'), COLS, 0, 'https://other.test/')).toEqual({ shown: 'https://other.test/' })
    expect(pressedLink(buffer('see https://other.test/'), COLS, 0, 'https://other.test/')).toEqual({ shown: 'https://other.test/' })
  })

  it('do not take as shown what starts above the rows that are joined', () => {
    const wrapped = (text) => ({ text, wrapped: true })
    const above = [full('https://example.test/?to='), ...Array.from({ length: 30 }, () => wrapped('b'.repeat(COLS)))]
    const inside = buffer(...above, wrapped('bbhttps://other.test/'))
    expect(linksAt(inside, COLS, 31).at(-1).whole).toBe(false)
    const apart = buffer(...above, wrapped('bb https://plain.test/'))
    expect(linksAt(apart, COLS, 31).at(-1)).toMatchObject({ text: 'https://plain.test/', whole: true })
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
  const colours = {}
  const moves = []
  const screen = buffer(...rows)
  let provider = null
  const terminal = {
    cols: COLS,
    buffer: { active: screen },
    options: { theme: { foreground: '#eeeeee', background: '#101010' } },
    parser: {
      registerOscHandler: (code, handler) => {
        colours[code] = handler
        return { dispose: () => delete colours[code] }
      }
    },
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
  return { terminal, links, listeners, colours, moves, open, provided, press }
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

  it('takes nothing as shown once a program has changed the colours of the terminal', () => {
    const { colours, provided, press, open } = harness()
    const [link] = provided()
    link.hover()
    for (const [code, data] of [[4, '1;?'], [10, '?'], [11, '?']]) {
      expect(colours[code](data)).toBe(false)
    }
    link.activate(press('touch'))
    expect(open).toHaveBeenLastCalledWith('https://example.test/a', 'https://example.test/a', undefined)
    expect(colours[4]('1;#101010')).toBe(false)
    link.activate(press('touch'))
    expect(open).toHaveBeenLastCalledWith('https://example.test/a', null, undefined)
  })

  it('listens to nothing once disposed', () => {
    const { links, listeners, colours } = harness()
    links.dispose()
    expect(Object.keys(listeners)).toEqual([])
    expect(Object.keys(colours)).toEqual([])
  })
})
