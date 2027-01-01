const RUN = 5
const FEWEST_WORDS = 4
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
  if (sharedRuns(said, read, RUN)) {
    return true
  }
  return said.length >= FEWEST_WORDS && sharedRuns(said, read, 2) >= (said.length - 1) * SHARED_PAIRS
}
