const encoder = new TextEncoder()

export function textToBytes(text) {
  return encoder.encode(text)
}

function encodeByHand(bytes) {
  let binary = ''
  const chunk = 0x8000
  for (let offset = 0; offset < bytes.length; offset += chunk) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + chunk))
  }
  return btoa(binary)
}

function decodeByHand(text) {
  const binary = atob(text)
  const bytes = new Uint8Array(binary.length)
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index)
  }
  return bytes
}

export function base64Codec(native = Uint8Array) {
  return {
    encode: typeof native.prototype.toBase64 === 'function' ? (bytes) => bytes.toBase64() : encodeByHand,
    decode: typeof native.fromBase64 === 'function' ? (text) => native.fromBase64(text) : decodeByHand
  }
}

const codec = base64Codec()

export function bytesToBase64(bytes) {
  return codec.encode(bytes)
}

export function base64ToBytes(text) {
  return codec.decode(text)
}

export function controlByte(character) {
  const code = character.toLowerCase().charCodeAt(0)
  if (character.length !== 1 || code < 97 || code > 122) {
    return null
  }
  return String.fromCharCode(code - 96)
}

export function isOneCharacter(text) {
  return [...text].length === 1 && text >= ' ' && text !== '\x7f'
}
