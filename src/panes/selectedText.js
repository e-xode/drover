import { linksAt } from './links'

const SEPARATOR = /[\s"'`“”«»()[\]{}<>\u2500-\u259f]/
const LEFT_BORDER = /^\s*[│┃] ?/
const RIGHT_BORDER = /\s*[│┃]\s*$/

function cellOf(buffer, cols, index) {
  return buffer.getLine(Math.floor(index / cols))?.getCell(index % cols)
}

function isTrailingHalf(buffer, cols, index) {
  return cellOf(buffer, cols, index)?.getWidth() === 0
}

function inWord(buffer, cols, index) {
  const chars = cellOf(buffer, cols, isTrailingHalf(buffer, cols, index) ? index - 1 : index)?.getChars()
  return Boolean(chars) && !SEPARATOR.test(chars)
}

function continues(buffer, cols, index) {
  return index % cols !== 0 || Boolean(buffer.getLine(index / cols)?.isWrapped)
}

function addressAt(buffer, cols, index) {
  const offset = ({ x, y }) => (y - 1) * cols + x - 1
  return linksAt(buffer, cols, Math.floor(index / cols), { acrossBreaks: false })
    .map(({ range }) => ({ first: offset(range.start), last: offset(range.end) }))
    .find(({ first, last }) => first <= index && index <= last)
}

export function snapped(buffer, cols, first, last) {
  return {
    first: isTrailingHalf(buffer, cols, first) ? first - 1 : first,
    last: (last + 1) % cols !== 0 && isTrailingHalf(buffer, cols, last + 1) ? last + 1 : last
  }
}

export function wordAt(buffer, cols, index) {
  const address = addressAt(buffer, cols, index)
  if (address) {
    return address
  }
  if (!inWord(buffer, cols, index)) {
    return null
  }
  let first = index
  let last = index
  while (first > 0 && continues(buffer, cols, first) && inWord(buffer, cols, first - 1)) {
    first -= 1
  }
  while (continues(buffer, cols, last + 1) && inWord(buffer, cols, last + 1)) {
    last += 1
  }
  return snapped(buffer, cols, first, last)
}

function withoutEdge(lines, border, reaching) {
  const written = reaching.filter((line) => line.trim())
  return written.length && written.every((line) => border.test(line)) ? lines.map((line) => line.replace(border, '')) : lines
}

export function withoutBorders(text) {
  const lines = text.split(/\r?\n/)
  if (lines.length < 2) {
    return text
  }
  const left = withoutEdge(lines, LEFT_BORDER, lines.slice(1))
  return withoutEdge(left, RIGHT_BORDER, left.slice(0, -1)).join(text.includes('\r\n') ? '\r\n' : '\n')
}
