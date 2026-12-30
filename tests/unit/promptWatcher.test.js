import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { claudeBox, createPromptWatcher, opencodeBox } from '../../src/panes/promptWatcher'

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
    expect(claudeBox(claude(`❯${NBSP}`), COLS)).toEqual({ first: 3, last: 3 })
    expect(claudeBox(claude('❯ this is a fairly long line of typed text', '  that must wrap onto a second row of the', '  box'), COLS)).toMatchObject({ first: 3, last: 5 })
    expect(claudeBox(claude('!'), COLS)).toMatchObject({ first: 3 })
    expect(claudeBox(claude('❯ with a title').map((row, index) => (index === 2 ? `${'─'.repeat(30)} my-project ──` : row)), COLS)).toMatchObject({ first: 3 })
  })

  it('is the > row on a Windows machine, under a rule that bears the name of the session', () => {
    const titled = `${'─'.repeat(COLS - 14)} my-session ─`
    const windows = ['● Ready.', '', titled, '> ', RULE, '  ⏵⏵ auto mode on (shift+tab to cycle)']
    expect(claudeBox(windows, COLS)).toEqual({ first: 3, last: 3 })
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
    expect(opencodeBox(OPENCODE_HOME)).toEqual({ first: 1, last: 3 })
    expect(opencodeBox(OPENCODE_SESSION)).toEqual({ first: 6, last: 8 })
  })

  it('is not a quoted message nor another screen', () => {
    expect(opencodeBox(['  ┃', '  ┃  hello', '  ┃', '', ''])).toBeNull()
    expect(opencodeBox(claude('❯ '))).toBeNull()
  })
})

describe('whether the prompt of Claude Code holds words', () => {
  function told(input, { offering = true, kind = 'claude', styles = {} } = {}) {
    const screen = claude(input)
    const fake = fakeTerminal(screen, (row, column) => (row === 3 ? styles[column] : undefined))
    const said = []
    createPromptWatcher(fake.terminal, {
      kind: () => kind,
      active: () => true,
      wanted: () => offering,
      found: () => {},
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
  function watched(screen, { kind = 'claude', active = true, offering = true } = {}) {
    const fake = fakeTerminal(screen)
    const found = []
    const state = { offering }
    const watcher = createPromptWatcher(fake.terminal, {
      kind: () => kind,
      active: () => active,
      wanted: () => state.offering,
      found: (value) => found.push(value),
      filled: () => {}
    })
    return { ...fake, found, state, watcher }
  }

  it('reads no row while no arrow is offered, and the whole screen once one is', () => {
    const screen = claude('❯ ')
    const { render, read, found, state, watcher } = watched(screen, { offering: false })
    render(0, screen.length - 1)
    render(3, 3)
    expect(read).toHaveLength(0)
    state.offering = true
    watcher.refresh()
    expect(read).toHaveLength(screen.length)
    expect(found.at(-1)).toBe(true)
  })

  it('reads again only the rows drawn', () => {
    const screen = claude('❯ ')
    const { render, read } = watched(screen)
    render(0, screen.length - 1)
    expect(read).toHaveLength(screen.length)
    render(3, 3)
    expect(read).toHaveLength(screen.length + 1)
  })

  it('reads no row for a hidden pane nor for a shell', () => {
    for (const options of [{ active: false }, { kind: 'bash' }]) {
      const { render, read, found } = watched(claude('❯ '), options)
      render(0, 5)
      expect(read).toHaveLength(0)
      expect(found).not.toContain(true)
    }
  })

  it('loses the prompt on a menu of the agent, so that no Enter goes there', () => {
    const screen = claude('❯ ')
    const { render, found } = watched(screen)
    render(0, screen.length - 1)
    screen.splice(2, 3, ' Do you want to proceed?', ' ❯ 1. Yes', '   2. No')
    render(0, screen.length - 1)
    expect(found).toEqual([true, false])
  })

  it('loses it while the history is scrolled back, and finds it again with the screen', () => {
    const { buffer, found, render } = watched(claude('❯ '))
    buffer.baseY = buffer.viewportY = 4
    render(0, 5)
    buffer.viewportY = 2
    render(0, 5)
    expect(found.at(-1)).toBe(false)
    buffer.viewportY = 4
    render(0, 5)
    expect(found.at(-1)).toBe(true)
  })
})

describe('the terminal pane given its size back', () => {
  it('reads the prompt again, though nothing new is drawn', () => {
    const pane = readFileSync(new URL('../../src/panes/TerminalPane.vue', import.meta.url), 'utf8')
    expect(pane).toMatch(/function resize\(\) \{\s*if \(canFit\(\)\) \{\s*grid\.fitVisible\(\)\s*promptWatcher\?\.refresh\(\)/)
  })
})
