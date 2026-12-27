const encoder = new TextEncoder()

export function textToBytes(text) {
  return encoder.encode(text)
}

export function bytesToBase64(bytes) {
  let binary = ''
  const chunk = 0x8000
  for (let offset = 0; offset < bytes.length; offset += chunk) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + chunk))
  }
  return btoa(binary)
}

export function base64ToBytes(text) {
  const binary = atob(text)
  const bytes = new Uint8Array(binary.length)
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index)
  }
  return bytes
}

export function controlByte(character) {
  const code = character.toLowerCase().charCodeAt(0)
  if (character.length !== 1 || code < 97 || code > 122) {
    return null
  }
  return String.fromCharCode(code - 96)
}
