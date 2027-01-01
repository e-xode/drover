import { backend } from '../backend'
import { errorKey } from './errors'
import { player } from './player'

export function createVoiceOut(api, out) {
  async function utterance(voice, text, language) {
    if (voice === 'device') {
      return { play: () => api.speechSpeak(text, language), stop: () => api.speechHush() }
    }
    const sound = await api.speechFetch(text, language)
    return { play: () => out.play(sound), stop: async () => out.stop() }
  }
  return { utterance, cancel: () => api.speechCancel(), wake: () => out.wake() }
}

export function spokenFailureKey(error, voice) {
  if (voice === 'device') {
    return 'replies.deviceFailed'
  }
  const key = errorKey(error)
  return key === 'errors.voice_failed' ? 'replies.noSound' : key
}

export const voiceOut = createVoiceOut(backend, player)
