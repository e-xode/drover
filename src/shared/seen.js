import { defaultStorage } from './storage'

const KEY = 'drover.seen'

export function seenKey(machineId, tmuxName) {
  return `${machineId}/${tmuxName}`
}

export function readSeen(storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return {}
  }
  try {
    const stamps = JSON.parse(store.getItem(KEY) ?? '{}')
    return stamps && typeof stamps === 'object' && !Array.isArray(stamps) ? stamps : {}
  } catch (err) {
    console.error(err)
    return {}
  }
}

export function writeSeen(stamps, storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return
  }
  try {
    store.setItem(KEY, JSON.stringify(stamps))
  } catch (err) {
    console.error(err)
  }
}
