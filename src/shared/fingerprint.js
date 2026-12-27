const FINGERPRINT = /SHA256:[A-Za-z0-9+/]+/g

export function compareFingerprint(text, expected) {
  if (!text.trim()) {
    return 'empty'
  }
  const found = text.match(FINGERPRINT)
  if (!found) {
    return 'unreadable'
  }
  return found.includes(expected) ? 'same' : 'different'
}
