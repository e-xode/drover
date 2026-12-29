import { defaultStorage } from './storage'

const KEY = 'drover.keySkipped'
const WITHOUT_KEY = ['missing', 'unreadable']
const CHOSEN = ['1', ...WITHOUT_KEY]

export function isSkipRemembered(state) {
  return WITHOUT_KEY.includes(state)
}

export function readKeySkipped(storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return false
  }
  try {
    return CHOSEN.includes(store.getItem(KEY))
  } catch (err) {
    console.error(err)
    return false
  }
}

export function writeKeySkipped(chosen, storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return
  }
  try {
    if (chosen) {
      store.setItem(KEY, '1')
    } else {
      store.removeItem(KEY)
    }
  } catch (err) {
    console.error(err)
  }
}
