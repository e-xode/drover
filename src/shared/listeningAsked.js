import { defaultStorage } from './storage'

const KEY = 'drover.listening'
const FORMER_KEY = 'drover.keyword'

export function listeningDestination(host) {
  return host ? `server:${host}` : 'device'
}

export function readListeningAsked(destination, storage) {
  const store = storage ?? defaultStorage()
  try {
    return store?.getItem(KEY) === destination
  } catch (err) {
    console.error(err)
    return false
  }
}

export function writeListeningAsked(destination, storage) {
  try {
    const store = storage ?? defaultStorage()
    store?.setItem(KEY, destination)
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
