import { demo } from './demo'

function memoryStorage() {
  const kept = new Map()
  return {
    getItem: (key) => kept.get(key) ?? null,
    setItem: (key, value) => kept.set(key, String(value)),
    removeItem: (key) => kept.delete(key)
  }
}

const memory = demo ? memoryStorage() : null

export function defaultStorage() {
  return memory ?? globalThis.localStorage
}
