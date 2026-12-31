export function createVoice(invoke, chosen = () => {}) {
  return {
    voiceGet: () => invoke('voice_get'),
    voiceChoose: (transcriber) => {
      chosen()
      return invoke('voice_choose', { transcriber })
    },
    voiceAddress: (address) => invoke('voice_address', { address }),
    voiceKey: (key, address) => invoke('voice_key', { key, address }),
    voiceTest: () => invoke('voice_test')
  }
}
