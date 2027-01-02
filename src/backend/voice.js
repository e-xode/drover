export function createVoice(invoke, chosen = () => {}) {
  return {
    voiceGet: () => invoke('voice_get'),
    voiceChoose: (transcriber) => {
      chosen()
      return invoke('voice_choose', { transcriber })
    },
    voiceAddress: ({ address, model }) => invoke('voice_address', { address, model }),
    voiceKey: (key, address) => invoke('voice_key', { key, address }),
    voiceTest: () => invoke('voice_test'),
    voiceOutput: () => invoke('voice_output')
  }
}
