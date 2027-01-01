export const ECHO = 'echo'

const RUN = 5
const FEWEST_WORDS = 2
const SHORT_WORDS = 4
const SHORT_KNOWN = 3
const SHARED_PAIRS = 0.6

function wordsOf(text) {
  return String(text ?? '').toLowerCase().normalize('NFD').replace(/\p{M}/gu, '').match(/[\p{L}\p{N}]+/gu) ?? []
}

function runsOf(words, length) {
  return words.slice(0, Math.max(0, words.length - length + 1)).map((_, start) => words.slice(start, start + length).join(' '))
}

function sharedRuns(heard, spoken, length) {
  const known = new Set(runsOf(spoken, length))
  return runsOf(heard, length).filter((run) => known.has(run)).length
}

export function echoes(heard, spoken) {
  const said = wordsOf(heard)
  const read = wordsOf(spoken)
  if (said.length < FEWEST_WORDS) {
    return false
  }
  if (said.length < SHORT_WORDS) {
    return sharedRuns(said, read, said.length) > 0
  }
  if (sharedRuns(said, read, RUN)) {
    return true
  }
  const pairs = sharedRuns(said, read, 2)
  if (said.length === SHORT_WORDS) {
    return pairs > 0 && sharedRuns(said, read, 1) >= SHORT_KNOWN
  }
  return pairs >= (said.length - 1) * SHARED_PAIRS
}
