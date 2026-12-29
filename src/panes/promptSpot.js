export const SPOT_SIZE_PX = 48
export const SPOT_COLUMNS = 4

const RULE_SHARE = 0.6
const CLAUDE_PROMPT = /^[❯>!](\s|$)/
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
      return { first: prompt, last, right: cols, start: 2, patch: true }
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
    return { first: top, last: bottom - 2, right: rows[bottom].trimEnd().length }
  }
  return null
}

const BOXES = { claude: claudeBox, opencode: opencodeBox }

function freeRow(box, used, cursor, composed) {
  const from = Math.max(0, box.right - SPOT_COLUMNS)
  for (let row = box.last; row >= box.first; row -= 1) {
    const typing = cursor.y === row && cursor.x + composed >= from
    if (!typing && !used(row, from, box.right, { ignoreDim: Boolean(box.patch) })) {
      return row
    }
  }
  return null
}

export function placeSpot({ box, grid, used, cursor, composed = 0 }) {
  const row = box ? freeRow(box, used, cursor, composed) : null
  if (row === null) {
    return null
  }
  const cellWidth = grid.width / grid.cols
  const cellHeight = grid.height / grid.rows
  const x = grid.left + (box.right - SPOT_COLUMNS / 2) * cellWidth
  const y = grid.top + (row + 0.5) * cellHeight
  return {
    top: Math.round(y - SPOT_SIZE_PX / 2),
    right: Math.round(grid.paneWidth - x - SPOT_SIZE_PX / 2),
    patch: box.patch ? { width: Math.floor(SPOT_COLUMNS * cellWidth), height: Math.floor(cellHeight) } : null
  }
}

export function createSpotWatcher(terminal, { kind, engine, composed, active, measure, moved }) {
  const texts = []
  let view = ''
  let told = ''

  function textOf(row) {
    const buffer = terminal.buffer.active
    return buffer.getLine(buffer.viewportY + row)?.translateToString(true) ?? ''
  }

  function used(row, from, to, { ignoreDim }) {
    const buffer = terminal.buffer.active
    const line = buffer.getLine(buffer.viewportY + row)
    for (let column = from; column < to; column += 1) {
      const cell = line?.getCell(column)
      if (cell && !(ignoreDim && cell.isDim()) && (cell.getChars().trim() || cell.isInverse())) {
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

  function find(range, cursor) {
    const matcher = BOXES[kind()]
    const buffer = terminal.buffer.active
    const scrolled = buffer.viewportY !== buffer.baseY
    if (scrolled || !matcher) {
      view = ''
      const fullScreen = engine() && buffer.type === 'alternate'
      return scrolled || fullScreen ? null : { first: cursor.y, last: cursor.y, right: terminal.cols }
    }
    read(range)
    return matcher(texts, terminal.cols)
  }

  function scan(range) {
    const grid = active() ? measure() : null
    if (!grid) {
      view = ''
      return
    }
    const buffer = terminal.buffer.active
    const cursor = { x: buffer.cursorX, y: buffer.baseY + buffer.cursorY - buffer.viewportY }
    const spot = placeSpot({
      box: find(range, cursor),
      grid: { ...grid, cols: terminal.cols, rows: terminal.rows },
      used,
      cursor,
      composed: composed()
    })
    const next = JSON.stringify(spot)
    if (next !== told) {
      told = next
      moved(spot)
    }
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
