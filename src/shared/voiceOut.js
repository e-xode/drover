import { backend } from '../backend'
import { errorKey } from './errors'
import { createPhonePlayer } from './phonePlayer'
import { player } from './player'
import { piecesOf } from './spokenText'

function inPieces(api, players, sound, others, language) {
  let stopped = false
  let fetching = false
  let cancelled = null
  const pieces = others.length + 1

  async function more() {
    if (stopped || !others.length) {
      return null
    }
    fetching = true
    try {
      return await api.speechFetch(others.shift(), language)
    } finally {
      fetching = false
    }
  }

  async function play(started, onSpeakers = false) {
    const out = onSpeakers && api.speechPlayable() ? players.phone : players.usual
    try {
      await out.play(sound, more, started)
    } finally {
      await cancelled
    }
  }

  async function stop() {
    stopped = true
    const out = api.speechPlayable() ? players.phone : players.usual
    out.stop()
    if (fetching) {
      cancelled ??= api.speechCancel().catch((err) => console.error(err))
    }
    await cancelled
  }

  return { play, stop, pieces }
}

export function createVoiceOut(api, out) {
  const players = { usual: out, phone: createPhonePlayer(api, out) }

  async function utterance(voice, text, language) {
    if (voice === 'device') {
      const play = (started = () => {}) => {
        started()
        return api.speechSpeak(text, language)
      }
      return { play, stop: () => api.speechHush() }
    }
    const [first, ...others] = piecesOf(text)
    const sound = await api.speechFetch(first, language)
    return inPieces(api, players, sound, others, language)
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
