export const PREVIEW_LINES = 3

const MARK = '… '
const WIDE = /[\u1100-\u115f\u2e80-\ua4cf\uac00-\ud7a3\uf900-\ufaff\ufe30-\ufe4f\uff00-\uff60\uffe0-\uffe6\u{1f300}-\u{1faff}\u{20000}-\u{3fffd}]/u

function cellsOf(character) {
  return WIDE.test(character) ? 2 : 1
}

function widthOf(text) {
  return Array.from(text).reduce((width, character) => width + cellsOf(character), 0)
}

function wordsOf(text) {
  return text.match(/[^ ]* |[^ ]+/g) ?? []
}

function wrapped(text, first, rest) {
  const lines = []
  let line = ''
  let used = 0
  const room = () => (lines.length ? rest : first)
  const turn = () => {
    lines.push(line)
    line = ''
    used = 0
  }
  for (const word of wordsOf(text)) {
    if (used && used + widthOf(word.trimEnd()) > room()) {
      turn()
    }
    for (const character of word) {
      if (used && character !== ' ' && used + cellsOf(character) > room()) {
        turn()
      }
      line += character
      used += cellsOf(character)
    }
  }
  lines.push(line)
  return lines
}

function endOf(text, room) {
  const words = wordsOf(text)
  let end = ''
  while (words.length && widthOf((words.at(-1) + end).trimEnd()) <= room) {
    end = words.pop() + end
  }
  return end
}

export function previewLines(text, { columns, used, limit }) {
  const whole = wrapped(text, columns - used, columns)
  if (whole.length <= limit) {
    return whole
  }
  const lines = wrapped(text, columns, columns)
  const last = lines.slice(lines.length - limit + 1)
  const before = lines.slice(0, lines.length - last.length).join('')
  return [MARK + endOf(before, columns - used - widthOf(MARK)), ...last]
}
