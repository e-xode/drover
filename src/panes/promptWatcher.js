const RULE_SHARE = 0.6
const CLAUDE_PROMPT = /^[❯>!](\s|$)/
const CLAUDE_TEXT_COLUMN = 2
const OPENCODE_EDGE = /^( *)╹▀{3,}/
const OPENCODE_ROWS = 4

function isRule(text = '', cols) {
  return text.startsWith('──') && text.endsWith('─') && text.length >= cols * RULE_SHARE
}

function isContinuation(text) {
  return text === '' || text.startsWith('  ')
}

export function claudeBox(rows, cols) {
  for (let prompt = rows.length - 2; prompt > 0; prompt -= 1) {
    if (!CLAUDE_PROMPT.test(rows[prompt]) || !isRule(rows[prompt - 1], cols)) {
      continue
    }
    let last = prompt
    while (last + 1 < rows.length && isContinuation(rows[last + 1])) {
      last += 1
    }
    if (isRule(rows[last + 1], cols)) {
      return { first: prompt, last }
    }
  }
  return null
}

export function opencodeBox(rows) {
  for (let bottom = rows.length - 1; bottom >= OPENCODE_ROWS; bottom -= 1) {
    const edge = OPENCODE_EDGE.exec(rows[bottom])
    if (!edge) {
      continue
    }
    const left = edge[1].length
    let top = bottom
    while (top > 0 && rows[top - 1][left] === '┃') {
      top -= 1
    }
    if (bottom - top < OPENCODE_ROWS || rows[bottom - 2].slice(left + 1).trim() !== '') {
      return null
    }
    return { first: top, last: bottom - 2 }
  }
  return null
}

const BOXES = { claude: claudeBox, opencode: opencodeBox }

function scrolledBack(buffer) {
  return buffer.viewportY !== buffer.baseY
}

function screenRows(terminal) {
  const buffer = terminal.buffer.active
  return Array.from({ length: terminal.rows }, (_, row) => buffer.getLine(buffer.viewportY + row)?.translateToString(true) ?? '')
}

export function pasteBlock(terminal, { kind, engine, drawn }) {
  if (!drawn) {
    return 'terminal'
  }
  const matcher = BOXES[kind]
  const buffer = terminal.buffer.active
  if (matcher) {
    return !scrolledBack(buffer) && matcher(screenRows(terminal), terminal.cols) ? '' : 'prompt'
  }
  return scrolledBack(buffer) || (engine && buffer.type === 'alternate') ? 'screen' : ''
}

export function createPasteGate(terminal, { screen, blocked }) {
  let watching = []

  function open() {
    watching.forEach((listener) => listener.dispose())
    watching = []
    blocked('')
  }

  function look() {
    if (!watching.length) {
      return
    }
    const reason = pasteBlock(terminal, screen())
    if (reason) {
      blocked(reason)
    } else {
      open()
    }
  }

  return {
    look,
    lets() {
      const reason = pasteBlock(terminal, screen())
      if (!reason) {
        open()
        return true
      }
      if (!watching.length) {
        watching = [terminal.onRender(look), terminal.onWriteParsed(look)]
      }
      blocked(reason)
      return false
    },
    release: open
  }
}

export function createPromptWatcher(terminal, { kind, active, wanted, found, filled }) {
  const texts = []
  let view = ''

  function textOf(row) {
    const buffer = terminal.buffer.active
    return buffer.getLine(buffer.viewportY + row)?.translateToString(true) ?? ''
  }

  function typedIn(row) {
    const buffer = terminal.buffer.active
    const line = buffer.getLine(buffer.viewportY + row)
    for (let column = CLAUDE_TEXT_COLUMN; column < terminal.cols; column += 1) {
      const cell = line?.getCell(column)
      if (cell && !cell.isDim() && !cell.isInverse() && cell.getChars().trim()) {
        return true
      }
    }
    return false
  }

  function holdsText({ first, last }) {
    for (let row = first; row <= last; row += 1) {
      if (typedIn(row)) {
        return true
      }
    }
    return false
  }

  function read(range) {
    const buffer = terminal.buffer.active
    const key = `${buffer.type} ${buffer.viewportY} ${terminal.cols} ${terminal.rows}`
    const whole = key !== view || !range
    view = key
    texts.length = terminal.rows
    const last = whole ? terminal.rows - 1 : Math.min(range.end, terminal.rows - 1)
    for (let row = whole ? 0 : range.start; row <= last; row += 1) {
      texts[row] = textOf(row)
    }
  }

  function find(range) {
    const matcher = wanted() ? BOXES[kind()] : null
    const buffer = terminal.buffer.active
    if (!matcher || scrolledBack(buffer)) {
      view = ''
      return null
    }
    read(range)
    return matcher(texts, terminal.cols)
  }

  function scan(range) {
    if (!active()) {
      view = ''
      return
    }
    const box = find(range)
    if (box && kind() === 'claude') {
      filled(holdsText(box))
    }
    found(Boolean(box))
  }

  const rendered = terminal.onRender(scan)

  return {
    refresh() {
      view = ''
      scan()
    },
    dispose() {
      rendered.dispose()
    }
  }
}
