const ADDRESS = /https?:\/\/[^\s<>"'`{}|\\^\u2500-\u259f]+/gi
const STARTS_ADDRESS = /^https?:\/\//i
const DECORATION = /^[\s\u2500-\u259f>|]*/
const ENDING = /[.,;:!?]/
const PAIRS = { ')': '(', ']': '[' }
const ROWS_AROUND = 30

function rowOf(line, cols) {
  let text = ''
  const columns = []
  for (let x = 0; x < cols; x += 1) {
    const cell = line.getCell(x)
    if (!cell || cell.getWidth() === 0) {
      continue
    }
    const chars = cell.getChars() || ' '
    text += chars
    for (let unit = 0; unit < chars.length; unit += 1) {
      columns.push({ first: x, last: x + cell.getWidth() - 1 })
    }
  }
  return { text, columns, wrapped: line.isWrapped }
}

function joinAt(above, below) {
  if (!above || !below) {
    return null
  }
  if (below.wrapped) {
    return 0
  }
  if (above.text.endsWith(' ')) {
    return null
  }
  const skip = DECORATION.exec(below.text)[0].length
  const rest = below.text.slice(skip)
  return rest && !STARTS_ADDRESS.test(rest) ? skip : null
}

function count(text, sign) {
  return text.split(sign).length - 1
}

export function trimAddress(text) {
  let kept = text
  while (kept) {
    const last = kept.at(-1)
    if (!ENDING.test(last) && !(PAIRS[last] && count(kept, PAIRS[last]) < count(kept, last))) {
      return kept
    }
    kept = kept.slice(0, -1)
  }
  return kept
}

function logicalLine(buffer, cols, row) {
  const rows = new Map()
  const read = (y) => {
    if (!rows.has(y)) {
      const line = y >= 0 ? buffer.getLine(y) : null
      rows.set(y, line ? rowOf(line, cols) : null)
    }
    return rows.get(y)
  }
  let top = row
  while (row - top < ROWS_AROUND && joinAt(read(top - 1), read(top)) !== null) {
    top -= 1
  }
  let text = ''
  const cells = []
  let skip = 0
  for (let y = top; skip !== null && read(y); y += 1) {
    const current = read(y)
    text += current.text.slice(skip)
    cells.push(...current.columns.slice(skip).map((column) => ({ ...column, row: y })))
    skip = y - row < ROWS_AROUND ? joinAt(current, read(y + 1)) : null
  }
  return { text, cells }
}

export function linksAt(buffer, cols, row) {
  const { text, cells } = logicalLine(buffer, cols, row)
  return [...text.matchAll(ADDRESS)]
    .map((match) => {
      const address = trimAddress(match[0])
      const start = cells[match.index]
      const end = cells[match.index + address.length - 1]
      return { text: address, range: { start: { x: start.first + 1, y: start.row + 1 }, end: { x: end.last + 1, y: end.row + 1 } } }
    })
    .filter(({ range }) => range.start.y <= row + 1 && row + 1 <= range.end.y)
}

export function shownIn(buffer, range) {
  if (range.start.y !== range.end.y) {
    return null
  }
  return buffer.getLine(range.start.y - 1)?.translateToString(false, range.start.x - 1, range.end.x).trim() ?? null
}

export function createLinks(terminal, { open, dragged = () => false }) {
  const screen = terminal.element.querySelector('.xterm-screen')
  let over = false
  let touch = false
  let taken = false

  const activates = (event) => event.button === 0 && (touch ? !dragged() : event.ctrlKey)
  const hover = () => (over = true)
  const leave = () => (over = false)

  function activate(event, uri, range) {
    if (activates(event)) {
      taken = true
      open(uri, shownIn(terminal.buffer.active, range))
    }
  }

  function hoverAgain({ clientX, clientY }) {
    const box = screen.getBoundingClientRect()
    const away = {
      clientX: clientX - box.left > box.width / 2 ? box.left + 1 : box.right - 1,
      clientY: clientY - box.top > box.height / 2 ? box.top + 1 : box.bottom - 1
    }
    for (const point of [away, { clientX, clientY }]) {
      screen.dispatchEvent(new MouseEvent('mousemove', point))
    }
  }

  function pointed(event) {
    touch = event.pointerType !== 'mouse'
    taken = false
    if (touch || event.ctrlKey) {
      hoverAgain(event)
    }
  }

  function pressed(event) {
    if (over && activates(event)) {
      event.preventDefault()
      event.stopPropagation()
    }
  }

  screen.addEventListener('pointerdown', pointed)
  screen.addEventListener('mousedown', pressed)
  terminal.options.linkHandler = { activate, hover, leave }
  const provider = terminal.registerLinkProvider({
    provideLinks(y, callback) {
      const found = linksAt(terminal.buffer.active, terminal.cols, y - 1).map(({ text, range }) => ({
        text,
        range,
        hover,
        leave,
        activate: (event) => activate(event, text, range)
      }))
      callback(found.length ? found : undefined)
    }
  })

  return {
    consume() {
      const was = taken
      taken = false
      return was
    },
    dispose() {
      screen.removeEventListener('pointerdown', pointed)
      screen.removeEventListener('mousedown', pressed)
      provider.dispose()
    }
  }
}
