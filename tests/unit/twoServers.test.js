import { createSSRApp, reactive } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createMockBackend } from '../../src/backend/mock'
import SpeechSettings from '../../src/components/SpeechSettings.vue'
import VoiceSettings from '../../src/components/VoiceSettings.vue'
import { i18n } from '../../src/i18n'
import { NO_SPEECH, NO_VOICE } from '../../src/shared/voice'
import { createFleetActions, fleet } from '../../src/stores/fleet'

const SIDES = {
  dictation: { own: 'voice', other: 'speech', address: 'setVoiceAddress', key: 'setVoiceKey', test: 'testVoice', typed: { address: 'https://dictation.example.test/v1', model: 'own-model' } },
  replies: { own: 'speech', other: 'voice', address: 'setSpeechAddress', key: 'setSpeechKey', test: 'testSpeech', typed: { address: 'https://replies.example.test/v1', model: 'own-model', name: 'own-voice' } }
}

async function store(query) {
  const state = reactive({ voice: NO_VOICE, speech: NO_SPEECH })
  const kept = new Map()
  const storage = { getItem: (key) => kept.get(key) ?? null, setItem: (key, value) => kept.set(key, String(value)), removeItem: (key) => kept.delete(key) }
  const actions = createFleetActions(createMockBackend(query), state, storage)
  await actions.readVoice()
  await actions.readSpeech()
  return { state, actions }
}

const copyOf = (value) => JSON.parse(JSON.stringify(value))

afterEach(() => {
  fleet.voice = NO_VOICE
  fleet.speech = NO_SPEECH
  i18n.global.locale.value = 'en'
  vi.restoreAllMocks()
})

describe('the server of the dictation and the server of the replies', () => {
  it.each(Object.entries(SIDES))('are two: what changes for the %s leaves the other as it was', async (name, side) => {
    const { state, actions } = await store('?voice=server&speech=server')
    const other = copyOf(state[side.other])

    await actions[side.address](side.typed)
    expect([state[side.own].address, state[side.own].model]).toEqual([side.typed.address, 'own-model'])
    expect(state[side.other]).toEqual(other)

    await actions[side.key]('an-example-key', side.typed.address)
    expect(state[side.own].hasKey).toBe(true)
    expect(state[side.other]).toEqual(other)

    await actions[side.key](null, side.typed.address)
    expect(state[side.own].hasKey).toBe(false)
    expect(state[side.other]).toEqual(other)
  })

  it.each([
    ['dictation', '?voice=refused&speech=server'],
    ['replies', '?voice=server&speech=refused']
  ])('refuse a key apart: one of the %s leaves the other accepted', async (name, query) => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const side = SIDES[name]
    const { state, actions } = await store(query)
    await expect(actions[side.test]()).rejects.toMatchObject({ code: 'voice_key_refused' })
    expect([state[side.own].refused, state[side.other].refused]).toEqual([true, false])
  })

  it('are two rows with two hosts, each named for itself', async () => {
    const { state } = await store('?voice=server&speech=server')
    fleet.voice = state.voice
    fleet.speech = state.speech
    i18n.global.locale.value = 'fr'
    const dictation = await renderToString(createSSRApp(VoiceSettings).use(i18n))
    const replies = await renderToString(createSSRApp(SpeechSettings).use(i18n))
    expect(dictation).toContain('Serveur de dictée')
    expect(dictation).toContain('voice.example.test')
    expect(dictation).not.toContain('Serveur de lecture')
    expect(dictation).not.toContain('speech.example.test')
    expect(replies).toContain('Serveur de lecture')
    expect(replies).toContain('speech.example.test')
    expect(replies).not.toContain('Serveur de dictée')
    expect(replies).not.toContain('voice.example.test')
  })
})
