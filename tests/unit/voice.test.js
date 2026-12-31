import { createSSRApp, reactive } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createMockBackend } from '../../src/backend/mock'
import { createVoice } from '../../src/backend/voice'
import VoiceSettings from '../../src/components/VoiceSettings.vue'
import { i18n } from '../../src/i18n'
import { DEFAULT_DICTATE, comboOf, isDefaultShortcut, pressesCombo, readDictateShortcut, refusalOf, writeDictateShortcut } from '../../src/shared/shortcuts'
import { NO_VOICE, dictatesWith, hostOf } from '../../src/shared/voice'
import { createFleetActions, fleet } from '../../src/stores/fleet'

const SERVER = { transcriber: 'server', choices: ['off', 'server'], address: 'https://voice.example.test/v1', hasKey: true, refused: false, keyword: true }

function memory(entries = {}) {
  const kept = new Map(Object.entries(entries))
  return { getItem: (key) => kept.get(key) ?? null, setItem: (key, value) => kept.set(key, String(value)), removeItem: (key) => kept.delete(key), kept }
}

function store(query) {
  const state = reactive({ voice: NO_VOICE, shortcut: [...DEFAULT_DICTATE] })
  const storage = memory()
  const api = createMockBackend(query)
  return { state, storage, api, actions: createFleetActions(api, state, storage) }
}

async function dictated(api, { handsFree = false, stop = true } = {}) {
  const seen = []
  const done = api.dictate('en', { recording: () => seen.push('recording'), ending: () => seen.push('ending') }, { handsFree })
  const outcome = done.then(
    (text) => ({ text }),
    (error) => ({ code: error.code })
  )
  await vi.advanceTimersByTimeAsync(100)
  if (stop) {
    await api.dictationStop()
  }
  await vi.advanceTimersByTimeAsync(10000)
  return { ...(await outcome), seen }
}

describe('the voice commands', () => {
  it('name what the core expects', async () => {
    const calls = []
    const voice = createVoice(async (...call) => calls.push(call))
    await voice.voiceGet()
    await voice.voiceChoose('server')
    await voice.voiceAddress('https://voice.example.test')
    await voice.voiceKey('a-key', 'https://voice.example.test')
    await voice.voiceKey(null)
    await voice.voiceTest()
    expect(calls).toEqual([['voice_get'], ['voice_choose', { transcriber: 'server' }], ['voice_address', { address: 'https://voice.example.test' }], ['voice_key', { key: 'a-key', address: 'https://voice.example.test' }], ['voice_key', { key: null }], ['voice_test']])
  })

  it('says when the transcriber is chosen', async () => {
    let chosen = 0
    const voice = createVoice(async () => {}, () => (chosen += 1))
    await voice.voiceChoose('server')
    expect(chosen).toBe(1)
  })
})

describe('voice to text in the preview', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => {
    vi.useRealTimers()
    vi.restoreAllMocks()
  })

  it('is off on a computer until a service is chosen', async () => {
    const { state, actions } = store('')
    await actions.readVoice()
    expect([state.voice.transcriber, state.voice.choices, dictatesWith(state.voice)]).toEqual(['off', ['off', 'server'], false])
    await actions.chooseTranscriber('server')
    expect(dictatesWith(state.voice)).toBe(true)
  })

  it('takes an https address only, and forgets the key when the server changes', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const { state, actions } = store('?voice=server')
    await expect(actions.setVoiceAddress('http://voice.example.test')).rejects.toMatchObject({ code: 'voice_address' })
    await actions.setVoiceAddress('https://voice.example.test/v2/')
    expect([state.voice.address, state.voice.hasKey]).toEqual(['https://voice.example.test/v2', true])
    await actions.setVoiceAddress('https://other.example.test')
    expect(state.voice.hasKey).toBe(false)
  })

  it('never hands a saved key back', async () => {
    const { state, actions } = store('?voice=server')
    await actions.readVoice()
    await actions.setVoiceKey('a-very-secret-key', state.voice.address)
    expect(state.voice.hasKey).toBe(true)
    expect(JSON.stringify(state.voice)).not.toContain('a-very-secret-key')
  })

  it('refuses a key typed for another address than the saved one', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const { state, actions } = store('?voice=server')
    await actions.readVoice()
    await actions.setVoiceKey(null)
    await expect(actions.setVoiceKey('a-key', 'https://other.example.test')).rejects.toMatchObject({ code: 'voice_address' })
    expect(state.voice.hasKey).toBe(false)
  })

  it.each([
    ['?voice=refused', 'voice_key_refused'],
    ['?voice=unreachable', 'voice_unreachable']
  ])('fails a test and a dictation with %s', async (query, code) => {
    const { api } = store(query)
    const tested = expect(api.voiceTest()).rejects.toMatchObject({ code })
    await vi.advanceTimersByTimeAsync(100)
    await tested
    expect(await dictated(api)).toMatchObject({ code })
  })

  it('records nothing for a server without a key', async () => {
    const { api } = store('?voice=server')
    await api.voiceKey(null)
    expect(await dictated(api)).toEqual({ code: 'voice_key_missing', seen: [] })
  })

  it('writes the words after the stop, and none while it records', async () => {
    const { api } = store('?voice=server')
    expect(await dictated(api)).toEqual({ text: 'run the tests again, then show me the diff', seen: ['recording', 'ending'] })
  })

  it('can answer that nothing was heard', async () => {
    const { api } = store('?voice=server&say=nothing')
    expect((await dictated(api)).text).toBe('')
  })

  it('ends a hands-free recording by itself', async () => {
    const { api } = store('?voice=server')
    expect((await dictated(api, { handsFree: true, stop: false })).seen).toEqual(['recording', 'ending'])
  })

  it('drops the reply of a dictation that is cancelled while it is written', async () => {
    const { api } = store('?voice=server')
    const done = api.dictate('en', {})
    await vi.advanceTimersByTimeAsync(100)
    await api.dictationStop()
    await vi.advanceTimersByTimeAsync(10)
    await api.dictationCancel()
    expect(await done).toBeNull()
  })

  it('reads the voice settings again after a refusal', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const state = reactive({ voice: NO_VOICE })
    const api = { voiceTest: () => Promise.reject({ code: 'voice_key_refused' }), voiceGet: async () => ({ ...SERVER, refused: true }) }
    await expect(createFleetActions(api, state, memory()).testVoice()).rejects.toMatchObject({ code: 'voice_key_refused' })
    expect(state.voice.refused).toBe(true)
  })
})

describe('the voice page of the settings', () => {
  async function page(voice, language = 'fr') {
    fleet.voice = voice
    i18n.global.locale.value = language
    return renderToString(createSSRApp(VoiceSettings).use(i18n))
  }

  afterEach(() => {
    fleet.voice = NO_VOICE
    i18n.global.locale.value = 'en'
  })

  it('shows one line while it is off, with a word for those who have their own software', async () => {
    const html = await page({ ...NO_VOICE, choices: ['off', 'server'] })
    expect(html).toContain('Désactivée')
    expect(html).toContain('Vous avez votre propre logiciel de dictée')
    expect(html).not.toContain('Adresse')
    expect(html).not.toContain('Mot-clé')
  })

  it('asks for an address and a key with a server, and offers the three keywords', async () => {
    const html = await page(SERVER)
    expect(html).toContain('type="password"')
    expect(html).toContain('placeholder="Enregistrée"')
    expect(html).toContain('Pas encore testé.')
    expect(html).toContain('ok capitaine')
    expect(html).toContain('>majordome')
  })

  it('leaves the server out when the phone transcribes, and the keyword out without a detector', async () => {
    const device = { ...SERVER, transcriber: 'device', choices: ['off', 'device', 'server'] }
    expect(await page(device)).not.toContain('type="password"')
    expect(await page({ ...device, keyword: false })).not.toContain('Mot-clé')
  })

  it('says a refused key stops everything', async () => {
    const html = await page({ ...SERVER, refused: true })
    expect(html).toContain('Plus rien n’est envoyé avant une nouvelle clé.')
    expect(html).toMatch(/<button class="button" type="button" disabled[^>]*>Tester/)
  })

  it('names the server by its host', () => {
    expect(hostOf('https://voice.example.test/v1')).toBe('voice.example.test')
  })
})

describe('what is said of the end of hands-free', () => {
  it.each([
    ['en', 'another window'],
    ['fr', 'autre fenêtre']
  ])('says in %s that another window does not stop it on a computer', (language, said) => {
    expect(i18n.global.t('handsFree.limitsDesktop', {}, { locale: language })).toContain(said)
  })
})

describe('the shortcut that dictates', () => {
  const none = { ctrlKey: false, altKey: false, metaKey: false, shiftKey: false }
  const pressed = (key, modifiers = {}) => ({ ...none, ...modifiers, key })

  it('is Ctrl+Shift+D until another is kept', () => {
    const storage = memory()
    expect(readDictateShortcut(storage)).toEqual(['ctrl', 'shift', 'D'])
    expect(pressesCombo(pressed('D', { ctrlKey: true, shiftKey: true }), readDictateShortcut(storage))).toBe(true)
    expect(pressesCombo(pressed('d', { ctrlKey: true }), readDictateShortcut(storage))).toBe(false)
    writeDictateShortcut(['alt', 'M'], storage)
    expect(readDictateShortcut(storage)).toEqual(['alt', 'M'])
    expect(isDefaultShortcut(readDictateShortcut(storage))).toBe(false)
    expect(readDictateShortcut(memory({ 'drover.shortcuts': '{"dictate":7}' }))).toEqual(['ctrl', 'shift', 'D'])
  })

  it.each([
    ['M', { ctrlKey: true, shiftKey: true }],
    ['m', { altKey: true }],
    ['F9', {}],
    [' ', { ctrlKey: true }]
  ])('accepts %s', (key, modifiers) => {
    expect(refusalOf(pressed(key, modifiers))).toBeNull()
  })

  it.each([
    ['C', { ctrlKey: true, shiftKey: true }, { reason: 'taken', name: 'copy' }],
    ['v', { ctrlKey: true }, { reason: 'taken', name: 'paste' }],
    ['F11', {}, { reason: 'taken', name: 'fullscreen' }],
    ['ArrowLeft', { altKey: true }, { reason: 'taken', name: 'moveTab' }],
    ['d', { ctrlKey: true }, { reason: 'letter' }],
    ['d', {}, { reason: 'alone' }],
    ['D', { shiftKey: true }, { reason: 'alone' }],
    ['€', { ctrlKey: true, altKey: true }, { reason: 'altGr' }],
    ['m', { metaKey: true }, { reason: 'system' }]
  ])('refuses %s %o', (key, modifiers, expected) => {
    expect(refusalOf(pressed(key, modifiers))).toEqual(expected)
  })

  it('writes each key once, modifiers first', () => {
    expect(comboOf(pressed('ArrowUp', { ctrlKey: true, altKey: false, shiftKey: true }))).toEqual(['ctrl', 'shift', 'up'])
  })

  it('is kept and reset by the store', () => {
    const { state, storage, actions } = store('')
    actions.setShortcut(['alt', 'M'])
    expect([state.shortcut, readDictateShortcut(storage)]).toEqual([['alt', 'M'], ['alt', 'M']])
  })
})
