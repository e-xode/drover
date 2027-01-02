import { afterEach, describe, expect, it, vi } from 'vitest'
import { createSpeech } from '../../src/backend/speech'
import { createSynthVoice, LEAST_UTTERANCE_MS, PER_CHARACTER_MS } from '../../src/backend/synthVoice'

function recorded() {
  const calls = []
  const invoke = async (command, args) => calls.push([command, args])
  return { calls, invoke }
}

function fakeSynth(voices) {
  const synth = {
    spoken: [],
    cancelled: 0,
    getVoices: () => voices,
    speak: (utterance) => synth.spoken.push(utterance),
    cancel: () => (synth.cancelled += 1),
    addEventListener: () => {}
  }
  return synth
}

const voice = (lang, localService = true) => ({ lang, localService, name: `${lang} ${localService}` })
const flush = () => new Promise((resolve) => setTimeout(resolve, 0))

describe('the speech commands', () => {
  afterEach(() => vi.unstubAllGlobals())

  it('hand the core the names of the contract', async () => {
    vi.stubGlobal('navigator', { userAgent: 'Linux; Android 15' })
    const { calls, invoke } = recorded()
    const speech = createSpeech(invoke)
    await speech.speechGet()
    await speech.speechChoose('server')
    await speech.speechAddress({ address: 'https://voice.example.test/v1', model: '', name: '' })
    await speech.speechKey(null, 'https://voice.example.test/v1')
    await speech.speechTest()
    await speech.speechFetch('Done.', 'en')
    await speech.speechCancel()
    await speech.speechSpeak('Done.', 'en')
    await speech.speechHush()
    await speech.speechDevice()
    await speech.speechPlay(new Uint8Array([1, 2, 3]).buffer)
    await speech.tabReply('m1', 'drv_api_claude_1', 'take')
    expect(calls).toEqual([
      ['speech_get', undefined],
      ['speech_choose', { voice: 'server' }],
      ['speech_address', { address: 'https://voice.example.test/v1', model: '', name: '' }],
      ['speech_key', { key: null, address: 'https://voice.example.test/v1' }],
      ['speech_test', undefined],
      ['speech_fetch', { text: 'Done.', language: 'en' }],
      ['speech_cancel', undefined],
      ['speech_speak', { text: 'Done.', language: 'en' }],
      ['speech_hush', undefined],
      ['speech_device', undefined],
      ['speech_play', { sound: 'AQID' }],
      ['tab_reply', { machineId: 'm1', tab: 'drv_api_claude_1', action: 'take' }]
    ])
  })

  it.each([
    ['Mozilla/5.0 (Linux; Android 15; wv)', true],
    ['Mozilla/5.0 (X11; Linux x86_64)', false],
    ['Mozilla/5.0 (Windows NT 10.0; Win64; x64)', false]
  ])('plays a fetched sound itself only on a phone (%s)', (userAgent, playable) => {
    vi.stubGlobal('navigator', { userAgent })
    expect(createSpeech(async () => {}).speechPlayable()).toBe(playable)
  })

  it('speaks with the webview on Windows, without asking the core', async () => {
    vi.stubGlobal('navigator', { userAgent: 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)' })
    const { calls, invoke } = recorded()
    const spoken = []
    const speech = createSpeech(invoke, { speak: async (text) => spoken.push(text), hush: () => spoken.push('hush'), available: async () => true })
    await speech.speechSpeak('Done.', 'en')
    await speech.speechHush()
    expect(await speech.speechDevice()).toBe(true)
    expect(spoken).toEqual(['Done.', 'hush'])
    expect(calls).toEqual([])
  })
})

describe('the voice of Windows', () => {
  it('uses only a voice of the computer, of the language of the reply', async () => {
    const synth = fakeSynth([voice('fr-FR', false), voice('en-US'), voice('fr-CA')])
    const speaking = createSynthVoice(
      () => synth,
      (text) => ({ text })
    ).speak('Fini.', 'fr')
    await flush()
    expect(synth.spoken.map((utterance) => utterance.voice.name)).toEqual(['fr-CA true'])
    synth.spoken[0].onend()
    await speaking
  })

  it('has no voice when every voice is a remote one', async () => {
    const synth = fakeSynth([voice('en-US', false)])
    const device = createSynthVoice(
      () => synth,
      (text) => ({ text })
    )
    expect(await device.available()).toBe(false)
    await expect(device.speak('Done.', 'en')).rejects.toMatchObject({ code: 'voice_failed' })
    expect(synth.spoken).toEqual([])
  })

  it('does not wait for ever for a voice that never ends', async () => {
    vi.useFakeTimers()
    const synth = fakeSynth([voice('en-US')])
    let ended = false
    createSynthVoice(
      () => synth,
      (text) => ({ text })
    )
      .speak('Done.', 'en')
      .then(() => (ended = true))
    await vi.advanceTimersByTimeAsync(LEAST_UTTERANCE_MS + 5 * PER_CHARACTER_MS - 1)
    expect(ended).toBe(false)
    const cancelled = synth.cancelled
    await vi.advanceTimersByTimeAsync(1)
    expect(ended).toBe(true)
    expect(synth.cancelled).toBe(cancelled + 1)
    vi.useRealTimers()
  })

  it('ends when hushed, whatever the webview then says', async () => {
    const synth = fakeSynth([voice('en-US')])
    const device = createSynthVoice(
      () => synth,
      (text) => ({ text })
    )
    const speaking = device.speak('Done.', 'en')
    await flush()
    device.hush()
    synth.spoken[0].onerror({ error: 'interrupted' })
    await expect(speaking).resolves.toBeUndefined()
    expect(synth.cancelled).toBeGreaterThan(0)
  })
})
