import { bytesToBase64 } from '../shared/bytes'
import { createSynthVoice } from './synthVoice'

function onWindows() {
  return /\bWindows\b/.test(globalThis.navigator?.userAgent || '')
}

function onAndroid() {
  return /\bAndroid\b/.test(globalThis.navigator?.userAgent || '')
}

export function createSpeech(invoke, synthVoice = createSynthVoice(() => globalThis.speechSynthesis)) {
  return {
    speechGet: () => invoke('speech_get'),
    speechChoose: (voice) => invoke('speech_choose', { voice }),
    speechAddress: ({ address, model, name }) => invoke('speech_address', { address, model, name }),
    speechKey: (key, address) => invoke('speech_key', { key, address }),
    speechTest: () => invoke('speech_test'),
    speechFetch: (text, language) => invoke('speech_fetch', { text, language }),
    speechCancel: () => invoke('speech_cancel'),
    speechSpeak: (text, language) => (onWindows() ? synthVoice.speak(text, language) : invoke('speech_speak', { text, language })),
    speechHush: async () => (onWindows() ? synthVoice.hush() : invoke('speech_hush')),
    speechPlayable: () => onAndroid(),
    speechPlay: (sound) => invoke('speech_play', { sound: bytesToBase64(new Uint8Array(sound)) }),
    speechDevice: () => (onWindows() ? synthVoice.available() : invoke('speech_device')),
    tabReply: (machineId, tmuxName, action) => invoke('tab_reply', { machineId, tab: tmuxName, action })
  }
}
