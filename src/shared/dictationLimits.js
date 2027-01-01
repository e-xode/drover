import { defaultStorage } from './storage'

const KEY = 'drover.dictationLimits'
export const SILENCES = [3, 6, 10]
export const LENGTHS = [120, 300, 600]
export const FREE_SILENCES = [1000, 1500, 2000, 3000]
export const DEFAULT_LIMITS = Object.freeze({ silence: 6, longest: 300, free: 1500 })

export function secondsShown(milliseconds, locale) {
  return (milliseconds / 1000).toLocaleString(locale)
}

function listed(value, values, usual) {
  return values.includes(value) ? value : usual
}

export function readDictationLimits(storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return DEFAULT_LIMITS
  }
  try {
    const kept = JSON.parse(store.getItem(KEY) ?? 'null')
    return {
      silence: listed(kept?.silence, SILENCES, DEFAULT_LIMITS.silence),
      longest: listed(kept?.longest, LENGTHS, DEFAULT_LIMITS.longest),
      free: listed(kept?.free, FREE_SILENCES, DEFAULT_LIMITS.free)
    }
  } catch (err) {
    console.error(err)
    return DEFAULT_LIMITS
  }
}

export function writeDictationLimits(limits, storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return
  }
  try {
    store.setItem(KEY, JSON.stringify(limits))
  } catch (err) {
    console.error(err)
  }
}
