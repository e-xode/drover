import { demo } from '../shared/demo'
import { createTauriBackend } from './tauri'

export const isNative = Boolean(globalThis.__TAURI_INTERNALS__)

export const backend = {}

async function chosenBackend() {
  if (demo) {
    const { createDemoBackend } = await import('./demo')
    return createDemoBackend(demo)
  }
  if (isNative) {
    return createTauriBackend()
  }
  const { createMockBackend } = await import('./mock')
  return createMockBackend(globalThis.location?.search || '')
}

export async function openBackend() {
  Object.assign(backend, await chosenBackend())
}
