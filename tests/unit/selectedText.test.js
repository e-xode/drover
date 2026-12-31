import { describe, expect, it } from 'vitest'
import { snapped, withoutBorders, wordAt } from '../../src/panes/selectedText'

const WIDE = /[\u4e00-\u9fff]|\p{Emoji_Presentation}/u

function cellsOf(text, cols) {
  const cells = Array.from(text).flatMap((chars) =>
    WIDE.test(chars) ? [{ getChars: () => chars, getWidth: () => 2 }, { getChars: () => '', getWidth: () => 0 }] : [{ getChars: () => chars, getWidth: () => 1 }]
  )
  while (cells.length < cols) {
    cells.push({ getChars: () => '', getWidth: () => 1 })
  }
  return cells
}

function bufferOf(cols, ...lines) {
  const rows = lines.map((line) => {
    const wrapped = line.startsWith('+')
    const cells = cellsOf(wrapped ? line.slice(1) : line, cols)
    return { isWrapped: wrapped, getCell: (x) => cells[x] }
  })
  return { getLine: (y) => rows[y] }
}

function wordOf(line, column, cols = 40) {
  return wordAt(bufferOf(cols, line), cols, column)
}

describe('the word under a long press', () => {
  it('stops at spaces, quotes, brackets and frames', () => {
    expect(wordOf('run npm-test now', 6)).toEqual({ first: 4, last: 11 })
    expect(wordOf('say "hello" (world)', 6)).toEqual({ first: 5, last: 9 })
    expect(wordOf('say "hello" (world)', 14)).toEqual({ first: 13, last: 17 })
    expect(wordOf('│src/main.js│', 3)).toEqual({ first: 1, last: 11 })
  })

  it('is nothing on a blank, a border, a quote or past the end', () => {
    expect(wordOf('a b', 1)).toBeNull()
    expect(wordOf('│ text │', 0)).toBeNull()
    expect(wordOf('say "hello"', 4)).toBeNull()
    expect(wordOf('short', 20)).toBeNull()
  })

  it('takes a whole address, its query and its brackets included', () => {
    const line = 'see (https://example.test/a_(b)?q=1&r=2).'
    const whole = { first: 5, last: 38 }
    expect(wordOf(line, 12, 60)).toEqual(whole)
    expect(wordOf(line, 28, 60)).toEqual(whole)
  })

  it('goes across a row the terminal wrapped, and not across two lines', () => {
    expect(wordAt(bufferOf(8, 'ab wrapp', '+ed done'), 8, 8)).toEqual({ first: 3, last: 9 })
    expect(wordAt(bufferOf(8, 'ab wrapp', 'ed done'), 8, 8)).toEqual({ first: 8, last: 9 })
  })

  it('keeps wide characters whole, whichever half is pressed', () => {
    expect(wordOf('go 漢字 now', 4)).toEqual({ first: 3, last: 6 })
    expect(wordOf('go 漢字 now', 6)).toEqual({ first: 3, last: 6 })
    expect(wordOf('ok 🎉 yes', 4)).toEqual({ first: 3, last: 4 })
  })

  it('snaps an end that lands inside a wide character outward', () => {
    const buffer = bufferOf(20, 'a漢字b')
    expect(snapped(buffer, 20, 2, 3)).toEqual({ first: 1, last: 4 })
    expect(snapped(buffer, 20, 0, 0)).toEqual({ first: 0, last: 0 })
  })
})

describe('the borders of a copy', () => {
  it('are removed from a bordered box', () => {
    expect(withoutBorders('│ first line      │\n│ second line     │\n│ third │')).toBe('first line\nsecond line\nthird')
    expect(withoutBorders('┃  one\n┃  two')).toBe(' one\n two')
  })

  it('are removed when the copy starts inside the box or stops before its right side', () => {
    expect(withoutBorders('first line   │\n│ second')).toBe('first line\nsecond')
  })

  it('stay on a single line, and where one line reaching the edge has none', () => {
    expect(withoutBorders('│ alone │')).toBe('│ alone │')
    const tree = '.\n├── src\n│   ├── main.js\n│   └── app.js\n└── docs'
    expect(withoutBorders(tree)).toBe(tree)
    expect(withoutBorders('| a |\n| b |')).toBe('| a |\n| b |')
  })

  it('keeps the line endings and empty lines', () => {
    expect(withoutBorders('│ a │\r\n\r\n│ b │')).toBe('a\r\n\r\nb')
  })
})
