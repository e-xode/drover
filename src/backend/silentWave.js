const RATE = 8000
const HEADER = 44
const SILENCE = 128

export function waveMilliseconds(wave) {
  return ((wave.byteLength - HEADER) / RATE) * 1000
}

export function silentWave(milliseconds) {
  const samples = Math.max(1, Math.round((milliseconds / 1000) * RATE))
  const bytes = new Uint8Array(HEADER + samples).fill(SILENCE, HEADER)
  const view = new DataView(bytes.buffer)
  const write = (at, text) => bytes.set([...text].map((character) => character.charCodeAt(0)), at)
  write(0, 'RIFF')
  view.setUint32(4, HEADER - 8 + samples, true)
  write(8, 'WAVEfmt ')
  view.setUint32(16, 16, true)
  view.setUint16(20, 1, true)
  view.setUint16(22, 1, true)
  view.setUint32(24, RATE, true)
  view.setUint32(28, RATE, true)
  view.setUint16(32, 1, true)
  view.setUint16(34, 8, true)
  write(36, 'data')
  view.setUint32(40, samples, true)
  return bytes.buffer
}
