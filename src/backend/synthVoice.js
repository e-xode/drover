import { within } from '../shared/within'

const VOICES_WAIT_MS = 2000
export const LEAST_UTTERANCE_MS = 30_000
export const PER_CHARACTER_MS = 200
const HUSHED = ['canceled', 'interrupted']

const usualUtterance = (text) => new SpeechSynthesisUtterance(text)

export function createSynthVoice(synth, utteranceOf = usualUtterance) {
  let turn = 0
  let finish = () => {}
  let saying = null

  async function localVoices() {
    const engine = synth()
    if (!engine) {
      return []
    }
    if (!engine.getVoices().length) {
      await within(new Promise((resolve) => engine.addEventListener('voiceschanged', resolve, { once: true })), VOICES_WAIT_MS)
    }
    return engine.getVoices().filter((voice) => voice.localService)
  }

  function hush() {
    turn += 1
    finish()
    synth()?.cancel()
  }

  async function speak(text, language) {
    hush()
    const mine = turn
    const voices = await localVoices()
    if (mine !== turn) {
      return
    }
    const voice = voices.find((item) => item.lang.startsWith(language)) ?? voices.find((item) => item.default) ?? voices[0]
    if (!voice) {
      throw { code: 'voice_failed', message: 'no local voice' }
    }
    const said = new Promise((resolve, reject) => {
      saying = utteranceOf(text)
      saying.voice = voice
      saying.lang = voice.lang
      saying.onend = () => resolve()
      saying.onerror = ({ error }) => (HUSHED.includes(error) ? resolve() : reject({ code: 'voice_failed', message: error }))
      finish = resolve
      synth().speak(saying)
    })
    const ending = await within(said, LEAST_UTTERANCE_MS + text.length * PER_CHARACTER_MS, 'endless')
    if (ending === 'endless' && mine === turn) {
      hush()
    }
  }

  return { speak, hush, available: async () => (await localVoices()).length > 0 }
}
