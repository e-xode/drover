import { createConcealment } from './concealed'

const ADDRESS = /https?:\/\/[^\s<>"'`{}|\\^\u2500-\u259f]+/gi
const SEPARATOR = /[\s<>"'`{}|\\^\u2500-\u259f]/
const STARTS_ADDRESS = /^https?:\/\//i
const DECORATION = /^[\s\u2500-\u259f>|]*/
const ENDING = /[.,;:!?]/
const PAIRS = { ')': '(', ']': '[' }
const ROWS_AROUND = 30

const nothingHidden = () => false

function rowOf(line, cols, hidden) {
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
      columns.push({ first: x, last: x + cell.getWidth() - 1, hidden: hidden(cell) })
    }
  }
  return { text, columns, wrapped: line.isWrapped }
}

function joinAt(above, below, acrossBreaks) {
  if (!above || !below) {
    return null
  }
  if (below.wrapped) {
    return 0
  }
  if (!acrossBreaks || above.text.endsWith(' ')) {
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

function logicalLine(buffer, cols, row, { acrossBreaks, hidden }) {
  const rows = new Map()
  const read = (y) => {
    if (!rows.has(y)) {
      const line = y >= 0 ? buffer.getLine(y) : null
      rows.set(y, line ? rowOf(line, cols, hidden) : null)
    }
    return rows.get(y)
  }
  let top = row
  while (row - top < ROWS_AROUND && joinAt(read(top - 1), read(top), acrossBreaks) !== null) {
    top -= 1
  }
  const above = joinAt(read(top - 1), read(top), acrossBreaks)
  const lead = top === 0 ? DECORATION.exec(read(0)?.text ?? '')[0].length : null

  let text = ''
  const cells = []
  let skip = above ?? 0
  let cutBelow = false
  for (let y = top; skip !== null && read(y); y += 1) {
    const current = read(y)
    text += current.text.slice(skip)
    cells.push(...current.columns.slice(skip).map((column) => ({ ...column, row: y })))
    const next = joinAt(current, read(y + 1), acrossBreaks)
    cutBelow = next !== null && y - row >= ROWS_AROUND
    skip = cutBelow ? null : next
  }
  return { text, cells, cutAbove: above !== null, lead, cutBelow }
}

function crossesBreak(buffer, { start, end }) {
  for (let y = start.y; y < end.y; y += 1) {
    if (!buffer.getLine(y).isWrapped) {
      return true
    }
  }
  return false
}

export function linksAt(buffer, cols, row, { acrossBreaks = true, hidden = nothingHidden } = {}) {
  const { text, cells, cutAbove, lead, cutBelow } = logicalLine(buffer, cols, row, { acrossBreaks, hidden })
  const headless = (index) => lead !== null && index > lead && !SEPARATOR.test(text.slice(lead, index))
  const cut = ({ index, 0: found }) =>
    headless(index) || (cutAbove && !SEPARATOR.test(text.slice(0, index))) || (cutBelow && index + found.length === text.length)
  return [...text.matchAll(ADDRESS)]
    .map((match) => {
      const address = trimAddress(match[0])
      const start = cells[match.index]
      const end = cells[match.index + address.length - 1]
      const range = { start: { x: start.first + 1, y: start.row + 1 }, end: { x: end.last + 1, y: end.row + 1 } }
      const whole = !cut(match) && !cells.slice(match.index, match.index + address.length).some((cell) => cell.hidden)
      return { text: address, range, broken: crossesBreak(buffer, range), whole }
    })
    .filter(({ range }) => range.start.y <= row + 1 && row + 1 <= range.end.y)
}

const startsAt = (range, { x, y }) => range.start.x === x && range.start.y === y
const covers = ({ start, end }, { x, y }) => (y > start.y || (y === start.y && x >= start.x)) && (y < end.y || (y === end.y && x <= end.x))
const overlaps = (first, second) => covers(first, second.start) || covers(second, first.start)

export function pressedLink(buffer, cols, row, text, hidden) {
  const link = linksAt(buffer, cols, row, { hidden }).find((found) => found.text === text)
  if (!link) {
    return { shown: null }
  }
  if (!link.broken) {
    return { shown: link.whole ? link.text : null }
  }
  const alone = linksAt(buffer, cols, row, { acrossBreaks: false, hidden }).find((found) => found.whole && startsAt(found.range, link.range.start))
  return { shown: null, alone: alone?.text }
}

export function declaredShown(buffer, cols, uri, range, hidden) {
  const links = linksAt(buffer, cols, range.start.y - 1, { hidden }).filter((found) => overlaps(found.range, range))
  if (links.some((found) => found.text !== uri)) {
    return null
  }
  const written = links.some((found) => found.whole && !found.broken && covers(found.range, range.start))
  return written ? uri : shownIn(buffer, range, hidden)
}

export function shownIn(buffer, range, hidden = nothingHidden) {
  if (range.start.y !== range.end.y) {
    return null
  }
  const line = buffer.getLine(range.start.y - 1)
  for (let x = range.start.x - 1; line && x < range.end.x; x += 1) {
    const cell = line.getCell(x)
    if (cell && cell.getWidth() > 0 && hidden(cell)) {
      return null
    }
  }
  return line?.translateToString(false, range.start.x - 1, range.end.x).trim() ?? null
}

export function createLinks(terminal, { open, dragged = () => false }) {
  const screen = terminal.element.querySelector('.xterm-screen')
  let over = false
  let touch = false
  let taken = false
  const concealment = createConcealment(terminal)
  const { hidden } = concealment

  const activates = (event) => event.button === 0 && (touch ? !dragged() : event.ctrlKey)
  const hover = () => (over = true)
  const leave = () => (over = false)

  function activate(event, uri, seen) {
    if (activates(event)) {
      taken = true
      const { shown, alone } = seen()
      open(uri, shown, alone)
    }
  }

  const declared = (event, uri, range) => activate(event, uri, () => ({ shown: declaredShown(terminal.buffer.active, terminal.cols, uri, range, hidden) }))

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
  terminal.options.linkHandler = { activate: declared, hover, leave }
  const provider = terminal.registerLinkProvider({
    provideLinks(y, callback) {
      const found = linksAt(terminal.buffer.active, terminal.cols, y - 1).map(({ text, range }) => ({
        text,
        range,
        hover,
        leave,
        activate: (event) => activate(event, text, () => pressedLink(terminal.buffer.active, terminal.cols, y - 1, text, hidden))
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
      concealment.dispose()
    }
  }
}
