const STOPPED = ['voice_key_refused', 'voice_paused']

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
