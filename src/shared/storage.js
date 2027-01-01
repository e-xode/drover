import { demo } from './demo'
import { keptInDemo } from './demoKept'

function memoryStorage(entries) {
  const kept = new Map(Object.entries(entries))
  return {
    getItem: (key) => kept.get(key) ?? null,
    setItem: (key, value) => kept.set(key, String(value)),
    removeItem: (key) => kept.delete(key)
  }
}

const memory = demo ? memoryStorage(keptInDemo(demo)) : null

export function defaultStorage() {
  return memory ?? globalThis.localStorage
}
