export const NO_VOICE = Object.freeze({ transcriber: 'off', choices: Object.freeze(['off']), address: '', model: '', hasKey: false, refused: false })

export const NO_SPEECH = Object.freeze({ voice: 'off', choices: Object.freeze(['off']), address: '', model: '', name: '', hasKey: false, refused: false })

export function dictatesWith(voice) {
  return voice.transcriber !== 'off'
}

export function onServer(voice) {
  return voice.transcriber === 'server'
}

export function hostOf(address) {
  try {
    return new URL(address).host
  } catch (err) {
    console.error(err)
    return ''
  }
}
