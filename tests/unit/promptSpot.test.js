import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { SPOT_COLUMNS, SPOT_SIZE_PX, claudeBox, createSpotWatcher, opencodeBox, placeSpot } from '../../src/panes/promptSpot'

const COLS = 46
const RULE = '─'.repeat(COLS)
const EDGE = `  ╹${'▀'.repeat(41)}`
const NBSP = '\u00a0'

const claude = (...input) => ['● Ready.', '', RULE, ...input, RULE, '  ⏵⏵ auto mode on (shift+tab to cycle)']

const CLAUDE_MENU = [
  RULE,
  ' Bash command',
  ' touch example.txt',
  '',
  ' Do you want to proceed?',
  ' ❯ 1. Yes',
  '   2. Yes, and always allow access to /home/c',
  '   4. No',
  '',
  ' tab to amend · esc to cancel'
]

const OPENCODE_HOME = [
  '',
  '  ┃',
  '  ┃  Ask anything… "Fix broken tests"',
  '  ┃',
  '  ┃  Build · Claude Opus 5.6 Anthropic',
  EDGE,
  '  /…/oc-…  shift+tab agents  ctrl+p commands'
]

const OPENCODE_SESSION = [' ⠇ New session                   +', '', '  ┃', '  ┃  hello', '  ┃', '', '  ┃', '  ┃', '  ┃', '  ┃  Build · Claude Opus 5.6 Anthropic', EDGE]

describe('the prompt of Claude Code on screen', () => {
  it('is the ❯ row between two rules, on one or several rows', () => {
    expect(claudeBox(claude(`❯${NBSP}`), COLS)).toEqual({ first: 3, last: 3, right: COLS, start: 2, patch: true })
    expect(claudeBox(claude('❯ this is a fairly long line of typed text', '  that must wrap onto a second row of the', '  box'), COLS)).toMatchObject({ first: 3, last: 5 })
    expect(claudeBox(claude('!'), COLS)).toMatchObject({ first: 3 })
    expect(claudeBox(claude('❯ with a title').map((row, index) => (index === 2 ? `${'─'.repeat(30)} my-project ──` : row)), COLS)).toMatchObject({ first: 3 })
  })

  it('is the > row on a Windows machine, under a rule that bears the name of the session', () => {
    const titled = `${'─'.repeat(COLS - 14)} my-session ─`
    const windows = ['● Ready.', '', titled, '> ', RULE, '  ⏵⏵ auto mode on (shift+tab to cycle)']
    expect(claudeBox(windows, COLS)).toEqual({ first: 3, last: 3, right: COLS, start: 2, patch: true })
    expect(claudeBox(['> a quoted line', '  and its end', RULE], COLS)).toBeNull()
    expect(claudeBox([RULE, '> a quoted line under a rule', '', 'and more text'], COLS)).toBeNull()
  })

  it('is the lowest one, not an earlier message nor a menu', () => {
    expect(claudeBox(['❯ an earlier message', ...claude('❯ now')], COLS)).toMatchObject({ first: 4 })
    expect(claudeBox(CLAUDE_MENU, COLS)).toBeNull()
    expect(claudeBox([RULE, '❯ 1. Yes', '   2. No', '', 'Enter to select'], COLS)).toBeNull()
    expect(claudeBox(['dev@preview:~$ ls', '❯ '], COLS)).toBeNull()
  })
})

describe('the input box of OpenCode on screen', () => {
  it('is found on its home screen and under a session', () => {
    expect(opencodeBox(OPENCODE_HOME)).toEqual({ first: 1, last: 3, right: 44 })
    expect(opencodeBox(OPENCODE_SESSION)).toEqual({ first: 6, last: 8, right: 44 })
  })

  it('is not a quoted message nor another screen', () => {
    expect(opencodeBox(['  ┃', '  ┃  hello', '  ┃', '', ''])).toBeNull()
    expect(opencodeBox(claude('❯ '))).toBeNull()
  })
})

const CELL = { width: 8, height: 15 }
const sizes = [CELL, { width: 7.83, height: 15.31 }, { width: 11, height: 22 }]

function grid(cell = CELL) {
  const width = COLS * cell.width
  return { left: 8, top: 8, width, height: 30 * cell.height, paneWidth: width + 16, cols: COLS, rows: 30 }
}

const box = { first: 20, last: 20, start: 2, right: COLS, patch: true }
const tall = { ...box, last: 22 }
const FREE = COLS - SPOT_COLUMNS

function place({ found = box, cell = CELL, typed = {}, dim = {}, cursor = { x: 5, y: 20 }, composed, wide } = {}) {
  const used = (row, from, to, { ignoreDim }) => (typed[row] ?? 0) > from || (!ignoreDim && (dim[row] ?? 0) > from)
  return placeSpot({ box: found, grid: grid(cell), used, cursor, composed, wide })
}

const centreY = (spot) => spot.top + SPOT_SIZE_PX / 2
const centreX = (spot, cell = CELL) => grid(cell).paneWidth - spot.right - SPOT_SIZE_PX / 2
const rowCentre = (row, cell = CELL) => 8 + (row + 0.5) * cell.height

describe('where the mic goes', () => {
  it('is inside the box, between the two rules, in its last columns, whatever the cell size', () => {
    for (const cell of sizes) {
      const spot = place({ cell })
      expect(Math.abs(centreY(spot) - rowCentre(20, cell))).toBeLessThanOrEqual(1)
      expect(Math.abs(centreX(spot, cell) - (8 + (COLS - 2) * cell.width))).toBeLessThanOrEqual(1)
      expect(spot.patch).toEqual({ width: Math.floor(SPOT_COLUMNS * cell.width), height: Math.floor(cell.height) })
    }
  })

  it('takes the lowest row of a taller box whose end is free', () => {
    expect(Math.abs(centreY(place({ found: tall, typed: { 20: COLS, 21: COLS }, cursor: { x: 9, y: 22 } })) - rowCentre(22))).toBeLessThanOrEqual(1)
    expect(Math.abs(centreY(place({ found: tall, typed: { 22: COLS }, cursor: { x: 9, y: 20 } })) - rowCentre(21))).toBeLessThanOrEqual(1)
  })

  it('hides rather than cover text or leave the box', () => {
    expect(place({ typed: { 20: FREE } })).not.toBeNull()
    expect(place({ typed: { 20: FREE + 1 } })).toBeNull()
    expect(place({ cursor: { x: FREE, y: 20 } })).toBeNull()
    expect(place({ found: tall, typed: { 20: COLS, 21: COLS, 22: COLS } })).toBeNull()
  })

  it('counts a word still being composed as text', () => {
    expect(place({ cursor: { x: 30, y: 20 }, composed: FREE - 31 })).not.toBeNull()
    expect(place({ cursor: { x: 30, y: 20 }, composed: FREE - 30 })).toBeNull()
  })

  it('lies over dim text of Claude Code, such as the placeholder of an empty prompt', () => {
    expect(place({ dim: { 20: COLS }, cursor: { x: 2, y: 20 } })).not.toBeNull()
  })

  it('hides from a full row of typed text, the cursor back at its start', () => {
    expect(place({ typed: { 20: COLS }, cursor: { x: 2, y: 20 } })).toBeNull()
  })

  it('has no patch and takes a blank row in the block of OpenCode, where the placeholder is text', () => {
    const block = { first: 1, last: 3, right: 44 }
    const spot = place({ found: block, typed: { 2: 44 }, cursor: { x: 5, y: 2 } })
    expect(Math.abs(centreY(spot) - rowCentre(3))).toBeLessThanOrEqual(1)
    expect(spot.patch).toBeNull()
    expect(place({ found: { first: 2, last: 2, right: 44 }, dim: { 2: 44 } })).toBeNull()
  })

  it('has no place without a box', () => {
    expect(place({ found: null })).toBeNull()
  })
})

describe('the room for two controls', () => {
  const columns = (cell) => Math.ceil(SPOT_SIZE_PX / cell.width) + SPOT_COLUMNS

  it('keeps the edge where it was and takes a patch wide enough for both, at any cell size', () => {
    for (const cell of sizes) {
      const narrow = place({ cell })
      const wide = place({ cell, wide: true })
      expect([wide.top, wide.right]).toEqual([narrow.top, narrow.right])
      expect(wide.patch.width).toBe(Math.floor(columns(cell) * cell.width))
      const boxEnd = 8 + COLS * cell.width
      const patchEnd = grid(cell).paneWidth - wide.right - wide.patch.right
      expect(Math.abs(patchEnd - boxEnd)).toBeLessThanOrEqual(1)
      expect(patchEnd - wide.patch.width).toBeLessThan(centreX(wide, cell) - SPOT_SIZE_PX - 8)
    }
  })

  it('needs the end of the row free for both', () => {
    const free = COLS - columns(CELL)
    expect(Math.abs(centreY(place({ found: tall, typed: { 22: free }, cursor: { x: 5, y: 20 }, wide: true })) - rowCentre(22))).toBeLessThanOrEqual(1)
    expect(Math.abs(centreY(place({ found: tall, typed: { 22: free + 1 }, cursor: { x: 5, y: 20 }, wide: true })) - rowCentre(21))).toBeLessThanOrEqual(1)
  })

  it('goes on the bottom rule of Claude Code when the words fill the box', () => {
    const full = { found: tall, typed: { 20: COLS, 21: COLS, 22: COLS }, cursor: { x: 9, y: 22 } }
    expect(place(full)).toBeNull()
    expect(Math.abs(centreY(place({ ...full, wide: true })) - rowCentre(23))).toBeLessThanOrEqual(1)
  })

  it('takes the blank row of OpenCode, and has no place without it', () => {
    const block = { first: 1, last: 3, right: 44 }
    expect(Math.abs(centreY(place({ found: block, typed: { 2: 44 }, cursor: { x: 5, y: 2 }, wide: true })) - rowCentre(3))).toBeLessThanOrEqual(1)
    expect(place({ found: block, typed: { 1: 44, 2: 44, 3: 44 }, wide: true })).toBeNull()
  })
})

describe('whether the prompt of Claude Code holds words', () => {
  function told(input, { offering = true, kind = 'claude', styles = {} } = {}) {
    const screen = claude(input)
    const fake = fakeTerminal(screen, (row, column) => (row === 3 ? styles[column] : undefined))
    const said = []
    createSpotWatcher(fake.terminal, {
      kind: () => kind,
      engine: () => true,
      composed: () => 0,
      active: () => true,
      measure: () => ({ left: 0, top: 0, width: COLS * 8, height: screen.length * 15, paneWidth: COLS * 8 }),
      moved: () => {},
      offering: () => offering,
      filled: (value) => said.push(value)
    })
    fake.render(0, screen.length - 1)
    return said
  }

  const dim = (from, to) => Object.fromEntries(Array.from({ length: to - from }, (_, index) => [from + index, 'dim']))

  it('is said from what follows the ❯', () => {
    expect(told('❯ run the tests')).toEqual([true])
    expect(told(`❯${NBSP}`)).toEqual([false])
  })

  it('is not a dim placeholder, nor the cursor drawn over it or alone', () => {
    expect(told('❯ Try "fix lint"', { styles: dim(2, 16) })).toEqual([false])
    expect(told('❯ Try "fix lint"', { styles: { ...dim(3, 16), 2: 'inverse' } })).toEqual([false])
    expect(told('❯ ', { styles: { 2: 'inverse' } })).toEqual([false])
  })

  it('is asked only while an arrow is offered, of Claude Code', () => {
    expect(told('❯ words', { offering: false })).toEqual([])
    expect(told('❯ words', { kind: 'bash' })).toEqual([])
  })
})

function fakeTerminal(screen, style = () => undefined) {
  const listeners = []
  const read = []
  const buffer = {
    type: 'normal',
    viewportY: 0,
    baseY: 0,
    cursorX: 2,
    cursorY: 3,
    getLine: (line) => {
      const row = line - buffer.baseY
      return {
        translateToString() {
          read.push(row)
          return screen[row] ?? ''
        },
        getCell: (column) => ({ getChars: () => screen[row]?.[column] ?? '', isDim: () => style(row, column) === 'dim', isInverse: () => style(row, column) === 'inverse' })
      }
    }
  }
  const terminal = {
    cols: COLS,
    rows: screen.length,
    buffer: { active: buffer },
    onRender: (listener) => {
      listeners.push(listener)
      return { dispose: () => listeners.splice(0) }
    }
  }
  return { terminal, buffer, read, render: (start, end) => listeners.forEach((listener) => listener({ start, end })) }
}

describe('the watch of the prompt', () => {
  function watched(screen, { kind = 'claude', active = true, engine = true } = {}) {
    const fake = fakeTerminal(screen)
    const moves = []
    const watcher = createSpotWatcher(fake.terminal, {
      kind: () => kind,
      engine: () => engine,
      composed: () => 0,
      active: () => active,
      measure: () => ({ left: 8, top: 8, width: COLS * 8, height: screen.length * 15, paneWidth: COLS * 8 + 16 }),
      moved: (spot) => moves.push(spot)
    })
    return { ...fake, moves, watcher }
  }

  it('reads again only the rows drawn, and says a place only when it changes', () => {
    const screen = claude('❯ ')
    const { render, read, moves, buffer } = watched(screen)
    render(0, screen.length - 1)
    expect(read).toHaveLength(screen.length)
    render(3, 3)
    expect(read).toHaveLength(screen.length + 1)
    expect(moves).toHaveLength(1)
    screen[3] = `❯ ${'x'.repeat(COLS - 2)}`
    buffer.cursorX = COLS - 1
    render(3, 3)
    expect(moves).toHaveLength(2)
    expect(moves[1]).toBeNull()
  })

  it('reads no row for a hidden pane', () => {
    const hidden = watched(claude('❯ '), { active: false })
    hidden.render(0, 5)
    expect([hidden.read.length, hidden.moves.length]).toEqual([0, 0])
  })

  it('hides while the history is scrolled back, and comes back with the screen', () => {
    for (const kind of ['claude', 'bash']) {
      const { buffer, moves, render } = watched(claude('❯ '), { kind })
      buffer.baseY = buffer.viewportY = 4
      render(0, 5)
      buffer.viewportY = 2
      render(0, 5)
      expect(moves.at(-1)).toBeNull()
      buffer.viewportY = 4
      render(0, 5)
      expect(moves.at(-1)).not.toBeNull()
    }
  })

  it('takes the end of the cursor row in a shell, without reading rows', () => {
    const { read, moves, render } = watched(['$ ls', 'a  b', '', '$ '], { kind: 'bash' })
    render(0, 3)
    expect(read).toHaveLength(0)
    expect(centreY(moves[0])).toBeCloseTo(8 + 3.5 * 15, -0.5)
    expect(moves[0].patch).toBeNull()
  })

  it('hides over a full-screen program of an engine tab, not where tmux cannot tell', () => {
    for (const [engine, shown] of [
      [true, false],
      [false, true]
    ]) {
      const { buffer, moves, render } = watched(['', '', '', ''], { kind: 'bash', engine })
      buffer.type = 'alternate'
      render(0, 3)
      expect(Boolean(moves.at(-1))).toBe(shown)
    }
  })
})

describe('the terminal pane given its size back', () => {
  it('reads the prompt again, though nothing new is drawn', () => {
    const pane = readFileSync(new URL('../../src/panes/TerminalPane.vue', import.meta.url), 'utf8')
    expect(pane).toMatch(/function resize\(\) \{\s*if \(canFit\(\)\) \{\s*grid\.fitVisible\(\)\s*spotWatcher\?\.refresh\(\)/)
  })
})
