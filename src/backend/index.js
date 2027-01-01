import { demo } from '../shared/demo'
import { createTauriBackend } from './tauri'

export const isNative = Boolean(globalThis.__TAURI_INTERNALS__)

export const backend = {}

async function usualBackend() {
  if (isNative) {
    return createTauriBackend()
  }
  const { createMockBackend } = await import('./mock')
  return createMockBackend(globalThis.location?.search || '')
}

async function demoBackend(usual) {
  const { createDemoBackend } = await import('./demo')
  const { clipboardRead, voiceGet, dictate, dictationStop, dictationCancel, keywordWatch, keywordStop, listenFreely, listenFreelyStop, listenFreelyHush } = usual
  return createDemoBackend(demo, { clipboardRead, voiceGet, dictate, dictationStop, dictationCancel, keywordWatch, keywordStop, listenFreely, listenFreelyStop, listenFreelyHush })
}

async function chosenBackend() {
  const usual = await usualBackend()
  return demo ? demoBackend(usual) : usual
}

export async function openBackend() {
  Object.assign(backend, await chosenBackend())
}
