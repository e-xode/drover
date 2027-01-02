import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { claudeBox, createPasteGate, createPromptWatcher, inputCursor, inputState, onAnswerRow, opencodeBox, pasteBlock } from '../../src/panes/promptWatcher'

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

  it('is asked only while an arrow is offered, of an agent', () => {
    expect(told('❯ words', { offering: false })).toEqual([])
    expect(told('❯ words', { kind: 'bash' })).toEqual([])
  })

  it('is said of the box of OpenCode, filled then empty', () => {
    const screen = OPENCODE_SESSION.map((row, index) => (index === 7 ? '  ┃  run the tests' : row))
    const fake = fakeTerminal(screen)
    const said = []
    createPromptWatcher(fake.terminal, {
      kind: () => 'opencode',
      active: () => true,
      wanted: () => true,
      found: () => {},
      filled: (value) => said.push(value)
    })
    fake.render(0, screen.length - 1)
    screen[7] = OPENCODE_SESSION[7]
    fake.render(7, 7)
    expect(said).toEqual([true, false])
  })
})

describe('what the input of an agent holds', () => {
  const state = (screen, { kind = 'claude', styles = {}, drawn = true } = {}) =>
    inputState(fakeTerminal(screen, (row, column) => (row === 3 ? styles[column] : undefined)).terminal, { kind, engine: true, drawn })

  it('tells typed text from an empty prompt of Claude Code and its dim placeholder', () => {
    expect(state(claude(`❯${NBSP}`))).toBe('empty')
    expect(state(claude('❯ Try "fix lint"'), { styles: Object.fromEntries(Array.from({ length: 14 }, (_, index) => [index + 2, 'dim'])) })).toBe('empty')
    expect(state(claude('❯ run the tests'))).toBe('text')
  })

  it('tells typed text from an empty box of OpenCode and its placeholder', () => {
    expect(state(OPENCODE_HOME, { kind: 'opencode' })).toBe('empty')
    expect(state(OPENCODE_SESSION, { kind: 'opencode' })).toBe('empty')
    expect(state(OPENCODE_SESSION.map((row, index) => (index === 7 ? '  ┃  run the tests' : row)), { kind: 'opencode' })).toBe('text')
  })

  it('counts the shell mode of both agents as not empty', () => {
    expect(state(claude(`!${NBSP}`))).toBe('text')
    expect(state(OPENCODE_HOME.map((row, index) => (index === 2 ? '  ┃  Run a command… "ls -la"' : row)), { kind: 'opencode' })).toBe('text')
    expect(state(OPENCODE_SESSION.map((row, index) => (index === 9 ? '  ┃  Shell' : row)), { kind: 'opencode' })).toBe('text')
  })

  it('does not take typed words for a placeholder of OpenCode', () => {
    const typed = (words) => OPENCODE_SESSION.map((row, index) => (index === 7 ? `  ┃  ${words}` : row))
    expect(state(typed('Ask anything about the build'), { kind: 'opencode' })).toBe('text')
    expect(state(typed('Run a command for me'), { kind: 'opencode' })).toBe('text')
    const whole = fakeTerminal(typed('Ask anything…'))
    Object.assign(whole.buffer, { cursorY: 7, cursorX: 18 })
    expect(inputState(whole.terminal, { kind: 'opencode', engine: true, drawn: true })).toBe('text')
    Object.assign(whole.buffer, { cursorX: 5 })
    expect(inputState(whole.terminal, { kind: 'opencode', engine: true, drawn: true })).toBe('empty')
  })

  it('says nothing of a prompt that is not on screen', () => {
    expect(state(CLAUDE_MENU)).toBe('hidden')
    expect(state(claude('❯ '), { drawn: false })).toBe('hidden')
    expect(state(claude('❯ '), { kind: 'bash' })).toBe('hidden')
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

function dialogTerminal(screen) {
  const fake = fakeTerminal(screen)
  const parsed = []
  fake.terminal.onWriteParsed = (listener) => {
    parsed.push(listener)
    return { dispose: () => parsed.splice(parsed.indexOf(listener), 1) }
  }
  Object.defineProperty(fake.terminal, 'rows', { get: () => screen.length })
  return { ...fake, parsed, write: () => [...parsed].forEach((listener) => listener()) }
}

const MENU = [' Do you want to proceed?', ' ❯ 1. Yes', '   2. No']

const KEYS = '  ↑/↓ to navigate · enter to submit · ctrl+g to edit in Vim · esc to cancel'
const SELECT_KEYS = '  ↑/↓ to navigate · enter to select · esc to cancel'

const question = (answer, { keys = KEYS, first = '    1. Red' } = {}) => [RULE, '  Ask · Colour', '', '  Which colour do you prefer?', '', first, '       About red', '    2. Blue', '       About blue', ...answer, '', keys]

const EMPTY_ANSWER = question(['  ❯ 3. Type something else'])

const PLAN = [
  '   Would you like to proceed?',
  '',
  '     1. Yes, and use auto mode',
  '     2. Yes, manually approve edits',
  '   ❯ 3. Tell Claude what to change',
  '        shift+tab to approve with this feedback',
  '',
  '   ctrl+g to edit in Vim · ~/.claude/plans/a-plan.md · esc to cancel'
]

describe('the free-text answer of a question of Claude Code', () => {
  function asked(screen, row, column, { kind = 'claude', engine = true } = {}) {
    const fake = fakeTerminal(screen)
    Object.assign(fake.buffer, { cursorY: row, cursorX: column })
    return { ...fake, answers: () => onAnswerRow(fake.terminal, { kind, engine }) }
  }

  const answers = (screen, row, column, options) => asked(screen, row, column, options).answers()

  it('is the numbered row that holds the cursor, empty or typed', () => {
    expect(answers(EMPTY_ANSWER, 9, 7)).toBe(true)
    expect(answers(question(['  ❯ 3. green, please']), 9, 20)).toBe(true)
    expect(answers(question(['  > 3. green']), 9, 12)).toBe(true)
    expect(answers(question(['  ❯ 3. green'], { keys: '  ↑/↓ to navigate · ←/→ to switch · enter to submit · esc to cancel' }), 9, 12)).toBe(true)
  })

  it('is followed on the rows its words wrap onto', () => {
    const wrapped = question(['  ❯ 3. a long answer that', '       goes on', '', '       and on'])
    expect(answers(wrapped, 12, 13)).toBe(true)
    expect(answers(wrapped, 10, 14)).toBe(true)
  })

  it('is found on a phone, where the keys under it wrap', () => {
    const narrow = [RULE, '    2. Blue', '  ❯ 3. Type something else', '   ', '  enter to submit · ctrl+g to edit in ', '  Vim · esc to cancel']
    expect(answers(narrow, 2, 7)).toBe(true)
  })

  it('is the ticked row of a question with several answers', () => {
    const keys = '  ↑/↓ to navigate · enter to confirm · ctrl+g to edit in Vim · esc to cancel'
    const several = [RULE, '    1. [ ] Red', '  ❯ 2. [✔] purple', '       Submit', '', keys]
    expect(answers(several, 2, 17)).toBe(true)
    expect(answers(several.with(2, '  ❯ 2. [ ] Type something else'), 2, 11)).toBe(true)
    expect(answers(several.with(2, '  ❯ 2. [ ] Blue'), 2, 2)).toBe(false)
    expect(answers(several.with(2, '  ❯    Submit'), 2, 0)).toBe(false)
  })

  it('is not a numbered option', () => {
    const screen = question(['    3. Type something else'], { keys: SELECT_KEYS, first: '  ❯ 1. Red' })
    expect(answers(screen, 5, 2)).toBe(false)
    expect(answers(EMPTY_ANSWER, 5, 2)).toBe(false)
    expect(answers(question(['  ❯ 3. Green'], { keys: SELECT_KEYS }), 9, 12)).toBe(false)
  })

  it('is not a permission menu, even on the row of it that takes words', () => {
    expect(answers(CLAUDE_MENU, 5, 1)).toBe(false)
    const amended = [' Do you want to proceed?', '   1. Yes', ' ❯ 2. No, and tell Claude what to do differently', '', ' esc to cancel']
    expect(answers(amended, 2, 10)).toBe(false)
    expect(answers(PLAN, 4, 8)).toBe(false)
    expect(answers(['  Exit plan mode?', '', '  ❯ 1. Yes', '    2. No', '', '  enter to confirm · esc to cancel'], 2, 9)).toBe(false)
  })

  it('is not a quoted row, which the cursor does not reach', () => {
    const quoted = ['● The dialog reads:', '  ❯ 3. Type something else', KEYS, RULE, '❯ ', RULE]
    expect(answers(quoted, 4, 2)).toBe(false)
    expect(answers([...quoted.slice(0, 2), '', 'and nothing asks'], 1, 7)).toBe(false)
  })

  it('is not read on a history scrolled back, in the copy mode of tmux, nor for another program', () => {
    const scrolled = asked(EMPTY_ANSWER, 9, 7)
    scrolled.buffer.baseY = 4
    expect(scrolled.answers()).toBe(false)
    const copying = asked(EMPTY_ANSWER.with(0, `${' '.repeat(30)}[4/92]`), 9, 7, { engine: false })
    copying.buffer.type = 'alternate'
    expect(copying.answers()).toBe(false)
    for (const kind of ['bash', 'opencode', 'codex']) {
      expect(answers(EMPTY_ANSWER, 9, 7, { kind })).toBe(false)
    }
  })

  it('takes dictated text, but is not the prompt that the send arrow needs', () => {
    const { terminal } = asked(EMPTY_ANSWER, 9, 7)
    const screen = { kind: 'claude', engine: true, drawn: true }
    expect(pasteBlock(terminal, screen)).toBe('prompt')
    expect(pasteBlock(terminal, { ...screen, answer: true })).toBe('')
    expect(inputState(terminal, screen)).toBe('hidden')
    expect(claudeBox(EMPTY_ANSWER, COLS)).toBeNull()
    expect(inputCursor(terminal, screen)).toBeNull()
    expect(inputCursor(terminal, { ...screen, answer: true })).toEqual({ row: 9, column: 7 })
  })

  it('is told by the watch only while the tab waits and is on screen', () => {
    const said = []
    const found = []
    const state = { waits: false, active: true }
    const fake = asked(EMPTY_ANSWER, 9, 7)
    createPromptWatcher(fake.terminal, {
      kind: () => 'claude',
      active: () => state.active,
      wanted: () => false,
      found: (value) => found.push(value),
      filled: () => {},
      waits: () => state.waits,
      answered: (value) => said.push(value)
    })
    fake.render(9, 9)
    expect(fake.read).toHaveLength(0)
    state.waits = true
    fake.render(9, 9)
    fake.buffer.cursorX = 2
    fake.render(9, 9)
    state.active = false
    fake.render(9, 9)
    expect(said).toEqual([false, true, false, false])
    expect(found).not.toContain(true)
  })
})

describe('where dictated text may be pasted', () => {
  const block = (screen, kind, { engine = true, drawn = true, alternate = false, scrolled = false } = {}) => {
    const fake = dialogTerminal(screen)
    fake.buffer.type = alternate ? 'alternate' : 'normal'
    if (scrolled) {
      fake.buffer.baseY = 4
      fake.buffer.viewportY = 2
    }
    return pasteBlock(fake.terminal, { kind, engine, drawn })
  }

  it('is the prompt of the agent, not a menu, a full-screen program nor a history scrolled back', () => {
    expect(block(claude('❯ '), 'claude')).toBe('')
    expect(block(OPENCODE_HOME, 'opencode', { alternate: true })).toBe('')
    for (const kind of ['claude', 'opencode']) {
      expect(block(MENU, kind)).toBe('prompt')
      expect(block(['~', '~', '-- INSERT --'], kind)).toBe('prompt')
    }
    expect(block(claude('❯ '), 'claude', { scrolled: true })).toBe('prompt')
  })

  it('is not, in a shell or another agent, a full-screen program of an engine tab nor a history scrolled back', () => {
    for (const kind of ['bash', 'codex']) {
      expect(block(MENU, kind)).toBe('')
      expect(block(['~', '~'], kind, { alternate: true })).toBe('screen')
      expect(block(['$ '], kind, { scrolled: true })).toBe('screen')
    }
  })

  it('is any screen but a scrolled one where tmux keeps the tab, as before', () => {
    expect(block(['$ '], 'bash', { engine: false, alternate: true })).toBe('')
  })

  it('is nowhere while the tab has drawn nothing yet', () => {
    expect(block([''], 'bash', { drawn: false })).toBe('terminal')
  })

  function gated(screen, kind = 'claude') {
    const fake = dialogTerminal(screen)
    const said = []
    const tab = { kind, engine: true, drawn: true }
    const gate = createPasteGate(fake.terminal, { screen: () => tab, blocked: (reason) => said.push(reason) })
    return { ...fake, gate, said, tab }
  }

  it('reads nothing while no text is kept for it', () => {
    const { gate, parsed, read, render } = gated(claude('❯ '))
    render(0, 5)
    expect(read).toHaveLength(0)
    expect(gate.lets()).toBe(true)
    expect(parsed).toHaveLength(0)
    const once = read.length
    render(0, 5)
    expect(read).toHaveLength(once)
  })

  it('says when the prompt is back, then stops looking', () => {
    const screen = [...MENU]
    const { gate, said, parsed, write, read } = gated(screen)
    expect(gate.lets()).toBe(false)
    write()
    expect(said).toEqual(['prompt', 'prompt'])
    screen.splice(0, screen.length, ...claude('❯ '))
    write()
    expect(said.at(-1)).toBe('')
    expect(parsed).toHaveLength(0)
    const once = read.length
    write()
    expect(read).toHaveLength(once)
  })

  it('opens for a shell once its full-screen program is left', () => {
    const { gate, said, parsed, buffer, write } = gated(['~', '~'], 'bash')
    buffer.type = 'alternate'
    expect(gate.lets()).toBe(false)
    buffer.type = 'normal'
    write()
    expect(said).toEqual(['screen', ''])
    expect(parsed).toHaveLength(0)
  })

  it('stops looking once the text is dropped', () => {
    const { gate, parsed, read, write } = gated([...MENU])
    gate.lets()
    gate.release()
    expect(parsed).toHaveLength(0)
    const once = read.length
    write()
    expect(read).toHaveLength(once)
  })

  it('is asked by the terminal pane before it pastes, and told to the dictation', () => {
    const pane = readFileSync(new URL('../../src/panes/TerminalPane.vue', import.meta.url), 'utf8')
    expect(pane).toMatch(/function insert\(text, \{ answer = false \} = \{\}\) \{\s*if \(disposed \|\| !isAttached\(\) \|\| !pasteGate\.lets\(answer\)\) \{\s*return false/)
    expect(pane).toMatch(/screen: \(\) => \(\{ kind: props\.tab\.kind, engine: props\.tab\.engine, drawn: shown\(\) \}\)/)
    expect(pane).toMatch(/return received\.value && !output\?\.behind\(\)/)
    expect(pane).toMatch(/insert,\s*pasteBlocked,\s*releasePaste:/)
  })
})

describe('the terminal pane given its size back', () => {
  it('reads the prompt again, though nothing new is drawn', () => {
    const pane = readFileSync(new URL('../../src/panes/TerminalPane.vue', import.meta.url), 'utf8')
    expect(pane).toMatch(/function resize\(\) \{\s*if \(canFit\(\)\) \{\s*grid\.fitVisible\(\)\s*promptWatcher\?\.refresh\(\)/)
  })
})

describe('the place of the input, for what is being dictated', () => {
  const screen = claude(`❯${NBSP}`)

  it('is the cursor in the prompt of the agent', () => {
    expect(inputCursor(fakeTerminal(screen).terminal, { kind: 'claude' })).toEqual({ row: 3, column: 2 })
  })

  it('is none while the cursor is outside the prompt, or no prompt is shown', () => {
    const fake = fakeTerminal(screen)
    fake.buffer.cursorY = 5
    expect(inputCursor(fake.terminal, { kind: 'claude' })).toBeNull()
    expect(inputCursor(fakeTerminal(CLAUDE_MENU).terminal, { kind: 'claude' })).toBeNull()
  })

  it('is none over a history scrolled back', () => {
    const fake = fakeTerminal(screen)
    fake.buffer.baseY = 4
    expect(inputCursor(fake.terminal, { kind: 'bash' })).toBeNull()
  })

  it('is none over a full-screen program of a tab of the engine, nor in the copy mode of tmux', () => {
    const fake = fakeTerminal(['dev@preview:~$ ', '', '', ''])
    fake.buffer.type = 'alternate'
    expect(inputCursor(fake.terminal, { kind: 'bash', engine: true })).toBeNull()
    expect(inputCursor(fake.terminal, { kind: 'bash', engine: false })).toEqual({ row: 3, column: 2 })
    const copying = fakeTerminal([`an older line${' '.repeat(20)}[4/92]`, '', '', ''])
    copying.buffer.type = 'alternate'
    expect(inputCursor(copying.terminal, { kind: 'bash', engine: false })).toBeNull()
  })
})
