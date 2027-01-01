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

async function demoBackend(usual) {
  const { createDemoBackend } = await import('./demo')
  const { clipboardRead, voiceGet, dictate, dictationStop, dictationCancel, listenFreely, listenFreelyStop, listenFreelyHush, speechGet, speechDevice, speechSpeak, speechHush } = usual
  return createDemoBackend(demo, { clipboardRead, voiceGet, dictate, dictationStop, dictationCancel, listenFreely, listenFreelyStop, listenFreelyHush, speechGet, speechDevice, speechSpeak, speechHush })
}

async function chosenBackend() {
  const usual = await usualBackend()
  return demo ? demoBackend(usual) : usual
}

export async function openBackend() {
  Object.assign(backend, keepingTranscripts(await chosenBackend(), transcripts.remember))
}
