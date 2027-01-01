import { shallowRef } from 'vue'
import { spokenText } from './prompt'
import { defaultStorage } from './storage'

const KEY = 'drover.transcripts'
const DAYS = ['today', 'yesterday']
export const KEPT_MS = 24 * 60 * 60 * 1000
export const MOST_ENTRIES = 500
export const MOST_CHARACTERS = 200_000

function isEntry(entry) {
  return Number.isInteger(entry?.id) && Number.isFinite(entry.at) && typeof entry.text === 'string' && spokenText(entry.text) !== ''
}

function bounded(entries) {
  let from = entries.length
  let characters = 0
  while (from > 0 && entries.length - from < MOST_ENTRIES && characters + entries[from - 1].text.length <= MOST_CHARACTERS) {
    from -= 1
    characters += entries[from].text.length
  }
  return entries.slice(from)
}

export function createTranscripts(storage, clock = () => Date.now()) {
  const entries = shallowRef([])
  let read = false
  const store = () => storage ?? defaultStorage()

  function stored() {
    try {
      const value = JSON.parse(store()?.getItem(KEY) ?? '[]')
      return Array.isArray(value) ? value.filter(isEntry).map(({ id, at, text }) => ({ id, at, text: spokenText(text) })) : []
    } catch {
      console.error('drover: the kept transcripts could not be read')
      return []
    }
  }

  function stillKept(now) {
    const known = read ? entries.value : stored()
    read = true
    return bounded(known.filter((entry) => Math.abs(now - entry.at) < KEPT_MS))
  }

  function save(next) {
    entries.value = next
    try {
      if (next.length) {
        store()?.setItem(KEY, JSON.stringify(next))
      } else {
        store()?.removeItem(KEY)
      }
    } catch {
      console.error('drover: the transcripts could not be saved')
    }
  }

  function purge() {
    save(stillKept(clock()))
  }

  function remember(heard) {
    const text = spokenText(heard)
    if (!text) {
      return
    }
    const now = clock()
    const before = stillKept(now)
    const id = before.reduce((most, entry) => Math.max(most, entry.id), 0) + 1
    save(bounded([...before, { id, at: now, text }]))
  }

  function eraseAll() {
    read = true
    save([])
  }

  function byDay() {
    const midnight = new Date(clock()).setHours(0, 0, 0, 0)
    const newest = [...entries.value].sort((first, second) => second.at - first.at || second.id - first.id)
    return DAYS.map((day) => ({ day, entries: newest.filter((entry) => (entry.at >= midnight) === (day === 'today')) })).filter((group) => group.entries.length)
  }

  return { entries, remember, purge, eraseAll, byDay }
}

export const transcripts = createTranscripts()
