export const MOST_SPOKEN = 700

const FENCE = /^\s*(`{3,}|~{3,})/
const TABLE_RULE = /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)+\|?\s*$/
const TABLE_ROW = /^\s*\|.*\|\s*$/
const HEADING = /^\s{0,3}#{1,6}\s+/
const QUOTE = /^\s*(>\s?)+/
const ITEM = /^\s*(?:[-*+]|\d{1,3}[.)])\s+(?:\[[ xX]\]\s*)?/
const RULE = /^\s*([-*_=]\s*){3,}$/
const CLOSED = /[.!?:;…]["'»”)\]]*$/
const SENTENCE_END = /[.!?…]["'»”)\]]*(?=\s)/g
const ADDRESS = /https?:\/\/[^\s<>()[\]`"']+[^\s<>()[\]`"'.,;:!?]/g
const PATH = /(?<![\w.~/\\-])(?:~|\.{1,2})?[\\/]?(?:[\w.@+-]+[\\/])+[\w.@+-]*/g
const HELD = '\u0001'
const SAYABLE = /[\p{L}\p{N}]/u
const SENTENCE_BREAK = /(?<=[.!?…]["'»”)\]]*) /
const PIECE_TARGETS = [40, 80, 160, 320]
const LONGEST_FIRST_PIECE = 160
const LONGEST_WHOLE_FIRST = 80
const CLAUSE_BREAK = /[,;:] /
const SHORTEST_REST = 20

function closingFence(mark) {
  return new RegExp(`^\\s*${mark[0]}{${mark.length},}\\s*$`)
}

function pastFence(lines, start, mark) {
  const closing = closingFence(mark)
  let end = start + 1
  while (end < lines.length && !closing.test(lines[end])) {
    end += 1
  }
  return end + 1
}

function startsTable(lines, index) {
  return TABLE_ROW.test(lines[index]) || (lines[index].includes('|') && TABLE_RULE.test(lines[index + 1] ?? ''))
}

function pastTable(lines, start) {
  let end = start + 1
  while (end < lines.length && lines[end].includes('|')) {
    end += 1
  }
  return end
}

function blocksOf(text) {
  const lines = text.replace(/<!--[\s\S]*?-->/g, '').split(/\r?\n/)
  const blocks = []
  let index = 0
  while (index < lines.length) {
    const fence = FENCE.exec(lines[index])
    if (fence) {
      blocks.push({ kind: 'code' })
      index = pastFence(lines, index, fence[1])
    } else if (startsTable(lines, index)) {
      blocks.push({ kind: 'table' })
      index = pastTable(lines, index)
    } else {
      if (lines[index].trim()) {
        blocks.push({ kind: 'line', line: lines[index] })
      }
      index += 1
    }
  }
  return blocks.filter((block, at) => block.kind === 'line' || blocks[at - 1]?.kind !== block.kind)
}

function hostOf(address) {
  try {
    return new URL(address).hostname
  } catch {
    console.error('an address in a reply could not be read')
    return ''
  }
}

function lastPart(path) {
  const parts = path.split(/[\\/]/).filter((part) => !['', '.', '..', '~'].includes(part))
  return parts.length > 2 && /\p{L}/u.test(path) ? parts.at(-1) : path
}

function withoutMarkup(line) {
  return line
    .replace(/`[^`]*`/g, (code) => code.replaceAll('<', HELD))
    .replace(/!\[[^\]]*\]\([^)]*\)/g, '')
    .replace(/<(https?:\/\/[^>\s]+)>/g, '$1')
    .replace(/<\/?[a-zA-Z][^<>]*>/g, '')
    .replace(/\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replaceAll(HELD, '<')
}

function withoutMarks(line) {
  return line
    .replace(/[`*]|~~/g, '')
    .replace(/(?<![\p{L}\p{N}])_+|_+(?![\p{L}\p{N}])/gu, '')
    .replace(/#+(?=\s|$)/g, (marks, at, whole) => (/[\p{L}\p{N}]/u.test(whole[at - 1] ?? '') ? marks : ''))
    .replace(/\p{Cf}|[\uFE00-\uFE0F]|\p{Emoji_Modifier}/gu, '')
    .replace(/\p{Extended_Pictographic}|\p{Regional_Indicator}|\p{Cc}/gu, ' ')
}

function spokenLine(line) {
  if (RULE.test(line)) {
    return ''
  }
  const unquoted = line.replace(QUOTE, '')
  const listed = HEADING.test(unquoted) || ITEM.test(unquoted)
  const bare = withoutMarkup(unquoted.replace(HEADING, '').replace(ITEM, ''))
    .replace(ADDRESS, hostOf)
    .replace(PATH, lastPart)
  const said = withoutMarks(bare).replace(/\s+/g, ' ').trim()
  return said && listed && !CLOSED.test(said) ? `${said}.` : said
}

function shortened(text, rest) {
  if (text.length <= MOST_SPOKEN) {
    return text
  }
  const head = text.slice(0, MOST_SPOKEN + 1)
  const end = [...head.matchAll(SENTENCE_END)].at(-1)
  const cut = end ? end.index + end[0].length : head.lastIndexOf(' ')
  return `${text.slice(0, cut > 0 ? cut : MOST_SPOKEN).trimEnd()} ${rest}`
}

export function spokenText(reply, phrases) {
  const said = blocksOf(String(reply ?? ''))
    .map((block) => (block.kind === 'line' ? spokenLine(block.line) : phrases[block.kind]))
    .filter(Boolean)
    .join(' ')
  return SAYABLE.test(said) ? shortened(said, phrases.rest) : ''
}

function cutWhenLong(sentence) {
  if (sentence.length <= LONGEST_FIRST_PIECE) {
    return [sentence]
  }
  const head = sentence.slice(0, LONGEST_FIRST_PIECE + 1)
  const comma = head.lastIndexOf(', ') + 1
  const cut = comma > PIECE_TARGETS[0] ? comma : head.lastIndexOf(' ')
  return cut > 0 ? [sentence.slice(0, cut), sentence.slice(cut + 1)] : [sentence]
}

function cutAtClause(sentence) {
  const found = sentence.length > LONGEST_WHOLE_FIRST ? CLAUSE_BREAK.exec(sentence) : null
  if (!found) {
    return null
  }
  const length = found.index + 1
  const rest = sentence.length - length - 1
  const balanced = length >= PIECE_TARGETS[0] && length <= LONGEST_FIRST_PIECE && rest >= SHORTEST_REST && rest <= 2 * length
  return balanced ? [sentence.slice(0, length), sentence.slice(length + 1)] : null
}

function nearerTarget(piece, sentence, count) {
  const target = PIECE_TARGETS[Math.min(count, PIECE_TARGETS.length) - 1]
  return piece.length + 1 + sentence.length - target < target - piece.length
}

export function piecesOf(text) {
  const [first, ...others] = text.split(SENTENCE_BREAK)
  const pieces = []
  for (const sentence of [...(cutAtClause(first) ?? cutWhenLong(first)), ...others]) {
    const piece = pieces.at(-1)
    const unsayable = !SAYABLE.test(sentence) || !SAYABLE.test(piece)
    if (piece && (unsayable || nearerTarget(piece, sentence, pieces.length))) {
      pieces[pieces.length - 1] = `${piece} ${sentence}`
    } else {
      pieces.push(sentence)
    }
  }
  return pieces
}
