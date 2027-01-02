import { demo } from '../shared/demo'
import { ECHO } from '../shared/echo'
import { within } from '../shared/within'
import { transcripts } from '../shared/transcripts'
import { createTauriBackend } from './tauri'

const VOICE_BOUND_MS = 2000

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
    listenFreely(language, events = {}, options) {
      const sentence = (text) => {
        if (events.sentence?.(text) !== ECHO) {
          remember(text)
        }
      }
      return chosen.listenFreely(language, { ...events, sentence }, options)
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
  const unread = { transcriber: 'off', choices: ['off', 'server'] }
  try {
    return await within(usual.voiceGet(), VOICE_BOUND_MS, unread)
  } catch (err) {
    console.error(err)
    return unread
  }
}

async function demoBackend(usual) {
  const { createDemoBackend } = await import('./demo')
  const { clipboardRead, dictate, dictationStop, dictationCancel, listenFreely, listenFreelyStop, listenFreelyHush, speechDevice, windowFullscreen } = usual
  const device = { clipboardRead, dictate, dictationStop, dictationCancel, listenFreely, listenFreelyStop, listenFreelyHush, speechDevice, windowFullscreen }
  return createDemoBackend(demo, device, await voiceAtOpening(usual))
}

async function chosenBackend() {
  const usual = await usualBackend()
  return demo ? demoBackend(usual) : usual
}

export async function openBackend() {
  Object.assign(backend, keepingTranscripts(await chosenBackend(), transcripts.remember))
}
