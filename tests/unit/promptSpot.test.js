import { describe, expect, it } from 'vitest'
import { SPOT_SIZE_PX, claudeBox, createSpotWatcher, opencodeBox, placeSpot } from '../../src/panes/promptSpot'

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
    expect(claudeBox(claude(`❯${NBSP}`), COLS)).toEqual({ prompt: 3, last: 3, start: 2, right: COLS })
    expect(claudeBox(claude('❯ this is a fairly long line of typed text', '  that must wrap onto a second row of the', '  box'), COLS)).toMatchObject({ prompt: 3, last: 5 })
    expect(claudeBox(claude('!'), COLS)).toMatchObject({ prompt: 3 })
    expect(claudeBox(claude('❯ with a title').map((row, index) => (index === 2 ? `${'─'.repeat(30)} my-project ──` : row)), COLS)).toMatchObject({ prompt: 3 })
  })

  it('is the lowest one, not an earlier message nor a menu', () => {
    expect(claudeBox(['❯ an earlier message', ...claude('❯ now')], COLS)).toMatchObject({ prompt: 4 })
    expect(claudeBox(CLAUDE_MENU, COLS)).toBeNull()
    expect(claudeBox([RULE, '❯ 1. Yes', '   2. No', '', 'Enter to select'], COLS)).toBeNull()
    expect(claudeBox(['dev@preview:~$ ls', '❯ '], COLS)).toBeNull()
  })
})

describe('the input box of OpenCode on screen', () => {
  it('is found on its home screen and under a session', () => {
    expect(opencodeBox(OPENCODE_HOME)).toEqual({ prompt: 2, last: 2, start: 5, right: 44 })
    expect(opencodeBox(OPENCODE_SESSION)).toEqual({ prompt: 7, last: 7, start: 5, right: 44 })
  })

  it('is not a quoted message nor another screen', () => {
    expect(opencodeBox(['  ┃', '  ┃  hello', '  ┃', '', ''])).toBeNull()
    expect(opencodeBox(claude('❯ '))).toBeNull()
  })
})

const GRID = { left: 8, top: 8, width: COLS * 8, height: 30 * 16, paneWidth: COLS * 8 + 16, cols: COLS, rows: 30 }
const box = { prompt: 20, last: 20, start: 2, right: COLS }
const promptTop = 8 + 20 * 16

function place({ found = box, buttons = 1, typedTo = 0, cursor = { x: 5, y: 20 } } = {}) {
  return placeSpot({ box: found, grid: GRID, buttons, used: (row, from) => typedTo > from, cursor })
}

describe('where the mic goes', () => {
  it('is centred on the prompt row, at its right end', () => {
    expect(place()).toEqual({ top: promptTop + 8 - SPOT_SIZE_PX / 2, right: 8 })
  })

  it('moves above the prompt row when typed text reaches it, sooner with the stop button', () => {
    expect(place({ typedTo: 41 })).toEqual({ top: promptTop + 8 - SPOT_SIZE_PX / 2, right: 8 })
    expect(place({ typedTo: 42 })).toEqual({ top: promptTop - SPOT_SIZE_PX, right: 8 })
    expect(place({ typedTo: 36, buttons: 2 })).toEqual({ top: promptTop - SPOT_SIZE_PX, right: 8 })
  })

  it('does not take the placeholder of an empty prompt for typed text', () => {
    expect(place({ typedTo: COLS, cursor: { x: 2, y: 20 } }).top).toBe(promptTop + 8 - SPOT_SIZE_PX / 2)
  })

  it('takes the bottom right of the terminal on any other screen', () => {
    expect(place({ found: null })).toEqual({ top: 8 + 30 * 16 - SPOT_SIZE_PX, right: 8 })
  })
})

function fakeTerminal(screen) {
  const listeners = []
  const read = []
  const buffer = {
    type: 'normal',
    viewportY: 0,
    baseY: 0,
    cursorX: 2,
    cursorY: 3,
    getLine: (row) => ({
      translateToString() {
        read.push(row)
        return screen[row] ?? ''
      },
      getCell: (column) => ({ getChars: () => screen[row]?.[column] ?? '', isDim: () => false, isInverse: () => false })
    })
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
  function watched(screen, { kind = 'claude', active = true } = {}) {
    const fake = fakeTerminal(screen)
    const moves = []
    const watcher = createSpotWatcher(fake.terminal, {
      kind: () => kind,
      buttons: () => 1,
      active: () => active,
      measure: () => ({ left: 8, top: 8, width: COLS * 8, height: screen.length * 16, paneWidth: COLS * 8 + 16 }),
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
    screen[3] = `❯ ${'x'.repeat(COLS - 4)}`
    buffer.cursorX = COLS - 2
    render(3, 3)
    expect(moves).toHaveLength(2)
    expect(moves[1].top).toBeLessThan(moves[0].top)
  })

  it('reads no row for a hidden pane, a shell or a scrolled back screen', () => {
    const hidden = watched(claude('❯ '), { active: false })
    hidden.render(0, 5)
    expect([hidden.read.length, hidden.moves.length]).toEqual([0, 0])

    const shell = watched(claude('❯ '), { kind: 'bash' })
    shell.render(0, 5)
    expect([shell.read.length, shell.moves.length]).toEqual([0, 1])

    const scrolled = watched(claude('❯ '))
    scrolled.buffer.baseY = 4
    scrolled.render(0, 5)
    expect(scrolled.read).toHaveLength(0)
    expect(scrolled.moves[0].top).toBe(8 + 6 * 16 - SPOT_SIZE_PX)
  })
})
