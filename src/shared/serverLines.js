const STOPPED = ['voice_key_refused', 'voice_paused']

function originOf(address) {
  try {
    return new URL(address).origin
  } catch (err) {
    console.error(err)
    return null
  }
}

export function sameServer(typed, stored) {
  return typed.trim() === stored || (originOf(typed.trim()) !== null && originOf(typed.trim()) === originOf(stored))
}

export function serverLines({ address, hasKey }, testState, sent) {
  if (!address) {
    return [{ text: 'settings.voice.noAddress' }]
  }
  if (!hasKey) {
    return [{ text: 'settings.voice.noKey' }]
  }
  if (STOPPED.includes(testState)) {
    return [{ text: `settings.voice.test.${testState}`, failed: true }]
  }
  if (testState === 'voice_unreachable') {
    return [{ text: sent }, { text: `settings.voice.test.${testState}`, failed: true }]
  }
  return [{ text: sent }]
}
