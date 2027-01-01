import { defaultStorage } from './storage'

const KEY = 'drover.listening'
const FORMER_KEY = 'drover.keyword'
const ASKED = '1'

export function readListeningAsked(storage) {
  const store = storage ?? defaultStorage()
  try {
    return store?.getItem(KEY) === ASKED
  } catch (err) {
    console.error(err)
    return false
  }
}

export function writeListeningAsked(storage) {
  try {
    const store = storage ?? defaultStorage()
    store?.setItem(KEY, ASKED)
  } catch (err) {
    console.error(err)
  }
}

export function forgetFormerListening(storage) {
  try {
    const store = storage ?? defaultStorage()
    store?.removeItem?.(FORMER_KEY)
  } catch (err) {
    console.error(err)
  }
}
