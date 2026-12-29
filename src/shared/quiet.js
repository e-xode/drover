import { defaultStorage } from './storage'

const KEY = 'drover.quiet'

export function isQuiet(fleet, machineId) {
  return fleet.quiet.includes(machineId)
}

export function readQuiet(storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return []
  }
  try {
    const ids = JSON.parse(store.getItem(KEY) ?? '[]')
    return Array.isArray(ids) ? ids.filter((id) => typeof id === 'string') : []
  } catch (err) {
    console.error(err)
    return []
  }
}

export function writeQuiet(ids, storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return
  }
  try {
    store.setItem(KEY, JSON.stringify(ids))
  } catch (err) {
    console.error(err)
  }
}
