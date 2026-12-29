export const SPOT_SIZE_PX = 40
export const SPOT_GAP_PX = 8

const RULE_SHARE = 0.6
const CLAUDE_PROMPT = /^[❯!](\s|$)/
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
      return { prompt, last, start: 2, right: cols }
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
    return { prompt: top + 1, last: bottom - 3, start: left + 3, right: rows[bottom].trimEnd().length }
  }
  return null
}

const BOXES = { claude: claudeBox, opencode: opencodeBox }

function reaches(box, used, cursor, from, lastRow) {
  if (box.last === box.prompt && cursor.y === box.prompt && cursor.x === box.start) {
    return false
  }
  for (let row = box.prompt; row <= lastRow; row += 1) {
    if (used(row, from, box.right)) {
      return true
    }
  }
  return false
}

export function placeSpot({ box, grid, buttons, used, cursor }) {
  const cellWidth = grid.width / grid.cols
  const cellHeight = grid.height / grid.rows
  const place = (y, column) => ({
    top: Math.max(0, Math.round(y)),
    right: Math.max(0, Math.round(grid.paneWidth - grid.left - column * cellWidth))
  })
  if (!box) {
    return place(grid.top + grid.height - SPOT_SIZE_PX, grid.cols)
  }
  const cluster = buttons * SPOT_SIZE_PX + (buttons - 1) * SPOT_GAP_PX
  const from = Math.max(0, Math.floor(box.right - cluster / cellWidth))
  const below = Math.max(0, Math.ceil((SPOT_SIZE_PX - cellHeight) / 2 / cellHeight))
  const lastRow = Math.min(box.last, box.prompt + below)
  const rowTop = grid.top + box.prompt * cellHeight
  const lifted = reaches(box, used, cursor, from, lastRow)
  return place(lifted ? rowTop - SPOT_SIZE_PX : rowTop + (cellHeight - SPOT_SIZE_PX) / 2, box.right)
}

export function createSpotWatcher(terminal, { kind, buttons, active, measure, moved }) {
  const texts = []
  let view = ''
  let told = ''

  function textOf(row) {
    const buffer = terminal.buffer.active
    return buffer.getLine(buffer.viewportY + row)?.translateToString(true) ?? ''
  }

  function used(row, from, to) {
    const buffer = terminal.buffer.active
    const line = buffer.getLine(buffer.viewportY + row)
    for (let column = from; column < to; column += 1) {
      const cell = line?.getCell(column)
      if (cell && !cell.isDim() && (cell.getChars().trim() || cell.isInverse())) {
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
    const matcher = BOXES[kind()]
    const buffer = terminal.buffer.active
    if (!matcher || buffer.viewportY !== buffer.baseY) {
      view = ''
      return null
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
    const box = find(range)
    const spot = placeSpot({
      box,
      grid: { ...grid, cols: terminal.cols, rows: terminal.rows },
      buttons: buttons(),
      used,
      cursor: { x: buffer.cursorX, y: buffer.baseY + buffer.cursorY - buffer.viewportY }
    })
    const next = `${spot.top} ${spot.right}`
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
