import { defaultStorage } from './storage'

const KEY = 'drover.keySkipped'
const REMEMBERED = ['missing', 'unreadable']
const EARLIER = { 1: 'missing' }

export function isSkipRemembered(state) {
  return REMEMBERED.includes(state)
}

export function readKeySkipped(storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return ''
  }
  try {
    const stored = store.getItem(KEY)
    const state = EARLIER[stored] || stored
    return isSkipRemembered(state) ? state : ''
  } catch (err) {
    console.error(err)
    return ''
  }
}

export function writeKeySkipped(state, storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return
  }
  try {
    if (isSkipRemembered(state)) {
      store.setItem(KEY, state)
    } else {
      store.removeItem(KEY)
    }
  } catch (err) {
    console.error(err)
  }
}
