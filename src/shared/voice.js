export const NO_VOICE = Object.freeze({ transcriber: 'off', choices: Object.freeze(['off']), address: '', hasKey: false, refused: false, keyword: false })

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
