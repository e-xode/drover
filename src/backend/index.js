import { demo } from '../shared/demo'
import { transcripts } from '../shared/transcripts'
import { createTauriBackend } from './tauri'

export const isNative = Boolean(globalThis.__TAURI_INTERNALS__)

export const backend = {}

export function keepingTranscripts(chosen, remember) {
  let discards = 0
  return {
    ...chosen,
    async dictate(...asked) {
      const before = discards
      const text = await chosen.dictate(...asked)
      if (before === discards) {
        remember(text)
      }
      return text
    },
    dictationCancel() {
      discards += 1
      return chosen.dictationCancel()
    },
    listenFreely(language, events = {}) {
      const sentence = (text) => {
        remember(text)
        events.sentence?.(text)
      }
      return chosen.listenFreely(language, { ...events, sentence })
    }
  }
}

async function usualBackend() {
  if (isNative) {
    return createTauriBackend()
  }
  const { createMockBackend } = await import('./mock')
  return createMockBackend(globalThis.location?.search || '')
}

async function voiceAtOpening(usual) {
  try {
    return await usual.voiceGet()
  } catch (err) {
    console.error(err)
    return { transcriber: 'off', choices: ['off', 'server'] }
  }
}

async function demoBackend(usual) {
  const { createDemoBackend } = await import('./demo')
  const { clipboardRead, dictate, dictationStop, dictationCancel, listenFreely, listenFreelyStop, listenFreelyHush, speechDevice, speechSpeak, speechHush, windowFullscreen } = usual
  const device = { clipboardRead, dictate, dictationStop, dictationCancel, listenFreely, listenFreelyStop, listenFreelyHush, speechDevice, speechSpeak, speechHush, windowFullscreen }
  return createDemoBackend(demo, device, await voiceAtOpening(usual))
}

async function chosenBackend() {
  const usual = await usualBackend()
  return demo ? demoBackend(usual) : usual
}

export async function openBackend() {
  Object.assign(backend, keepingTranscripts(await chosenBackend(), transcripts.remember))
}
