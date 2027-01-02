import { defaultStorage } from './storage'

const KEY = 'drover.hidden'

export function hiddenKey(machineId, session) {
  return `${machineId}/${session}`
}

export function isHidden(fleet, machineId, session) {
  return Boolean(fleet.sessions[machineId]?.some((item) => item.name === session && item.hidden))
}

export function readHidden(storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return []
  }
  try {
    const keys = JSON.parse(store.getItem(KEY) ?? '[]')
    return Array.isArray(keys) ? keys.filter((key) => typeof key === 'string') : []
  } catch (err) {
    console.error(err)
    return []
  }
}

export function writeHidden(keys, storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return
  }
  try {
    store.setItem(KEY, JSON.stringify(keys))
  } catch (err) {
    console.error(err)
  }
}
