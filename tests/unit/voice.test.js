import { createSSRApp, reactive } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createMockBackend } from '../../src/backend/mock'
import { createVoice } from '../../src/backend/voice'
import { DEFAULT_LIMITS } from '../../src/shared/dictationLimits'
import FreeListeningDialog from '../../src/components/FreeListeningDialog.vue'
import ServerLink from '../../src/components/ServerLink.vue'
import VoiceSettings from '../../src/components/VoiceSettings.vue'
import { i18n } from '../../src/i18n'
import { DEFAULT_DICTATE, comboOf, isDefaultShortcut, pressesCombo, readDictateShortcut, refusalOf, writeDictateShortcut } from '../../src/shared/shortcuts'
import { NO_VOICE, dictatesWith, hostOf } from '../../src/shared/voice'
import { actions, createFleetActions, fleet } from '../../src/stores/fleet'

const SERVER = { transcriber: 'server', choices: ['off', 'server'], address: 'https://voice.example.test/v1', model: '', hasKey: true, refused: false }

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

async function dictated(api) {
  const seen = []
  const done = api.dictate('en', { recording: () => seen.push('recording'), ending: () => seen.push('ending') })
  const outcome = done.then(
    (text) => ({ text }),
    (error) => ({ code: error.code })
  )
  await vi.advanceTimersByTimeAsync(100)
  await api.dictationStop()
  await vi.advanceTimersByTimeAsync(10000)
  return { ...(await outcome), seen }
}

describe('the voice commands', () => {
  it('name what the core expects', async () => {
    const calls = []
    const voice = createVoice(async (...call) => calls.push(call))
    await voice.voiceGet()
    await voice.voiceChoose('server')
    await voice.voiceAddress({ address: 'https://voice.example.test', model: 'own-model' })
    await voice.voiceKey('a-key', 'https://voice.example.test')
    await voice.voiceKey(null)
    await voice.voiceTest()
    expect(calls).toEqual([['voice_get'], ['voice_choose', { transcriber: 'server' }], ['voice_address', { address: 'https://voice.example.test', model: 'own-model' }], ['voice_key', { key: 'a-key', address: 'https://voice.example.test' }], ['voice_key', { key: null }], ['voice_test']])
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
    await expect(actions.setVoiceAddress({ address: 'http://voice.example.test', model: '' })).rejects.toMatchObject({ code: 'voice_address' })
    await actions.setVoiceAddress({ address: 'https://voice.example.test/v2/', model: 'own-model' })
    expect([state.voice.address, state.voice.model, state.voice.hasKey]).toEqual(['https://voice.example.test/v2', 'own-model', true])
    await actions.setVoiceAddress({ address: 'https://other.example.test', model: '' })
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
  async function page(voice, shown = '', language = 'fr') {
    fleet.voice = voice
    i18n.global.locale.value = language
    return renderToString(createSSRApp(VoiceSettings, { page: shown }).use(i18n))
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
  })

  it('asks for an address and a key on the page of the server, and offers no keyword', async () => {
    const server = await page(SERVER, 'server')
    expect(server).toContain('type="password"')
    expect(server).toContain('placeholder="Enregistrée"')
    expect(server).toContain('Pas encore testé.')
    const main = await page(SERVER)
    expect(main).toContain('Chaque phrase part à l’agent sans confirmation.')
    expect(main).toMatch(/data-opens="dictationServer"[\s\S]*Serveur de dictée[\s\S]*voice\.example\.test[\s\S]*Votre voix est envoyée à cette adresse\./)
    expect(main).not.toContain('type="password"')
    expect(main + server).not.toContain('Mot-clé')
  })

  it('offers an optional model on the page of the server only', async () => {
    const html = await page(SERVER, 'server')
    expect(html).toContain('Modèle')
    expect(html).toContain('placeholder="Facultatif"')
    expect(await page(SERVER)).not.toContain('voice-model')
  })

  it('leaves the server out when the phone transcribes', async () => {
    const device = { ...SERVER, transcriber: 'device', choices: ['off', 'device', 'server'] }
    const html = await page(device)
    expect(html).not.toContain('type="password"')
    expect(html).not.toContain('Serveur de dictée')
    expect(html).toContain('Le service vocal du téléphone transcrit.')
  })

  it('says a refused key stops everything', async () => {
    const html = await page({ ...SERVER, refused: true }, 'server')
    expect(html).toContain('Plus rien n’est envoyé avant une nouvelle clé.')
    expect(html).toMatch(/<button class="button" type="button" disabled[^>]*>Tester/)
  })

  it.each([
    [{ address: '', hasKey: false }, 'Aucune adresse\u00a0: rien n’est envoyé.'],
    [{ hasKey: false }, 'Aucune clé\u00a0: rien n’est envoyé.'],
    [{ refused: true }, 'Plus rien n’est envoyé avant une nouvelle clé.'],
    [{}, 'Votre voix est envoyée à cette adresse.']
  ])('says on the row of the server what %o means', async (change, said) => {
    expect(await page({ ...SERVER, ...change })).toContain(said)
  })

  it.each([
    [{ address: '', hasKey: false }, '', [['settings.voice.noAddress', false]]],
    [{ hasKey: false }, '', [['settings.voice.noKey', false]]],
    [{}, 'voice_key_refused', [['settings.voice.test.voice_key_refused', true]]],
    [{}, 'voice_paused', [['settings.voice.test.voice_paused', true]]],
    [{}, 'voice_unreachable', [['settings.voice.hint.server', false], ['settings.voice.test.voice_unreachable', true]]],
    [{}, 'ok', [['settings.voice.hint.server', false]]]
  ])('writes the row of the dictation server for %o and « %s »', async (change, testState, lines) => {
    i18n.global.locale.value = 'en'
    const props = { name: 'Dictation server', opens: 'dictationServer', address: SERVER.address, hasKey: true, testState, sent: 'settings.voice.hint.server', ...change }
    const html = await renderToString(createSSRApp(ServerLink, props).use(i18n))
    const shown = [...html.matchAll(/<span class="(server-link__line[^"]*)"[^>]*>([^<]*)</g)].map(([, names, text]) => [text, names.includes('--failed')])
    expect(shown).toEqual(lines.map(([key, failed]) => [i18n.global.t(key), failed]))
  })

  it('names the server by its host', () => {
    expect(hostOf('https://voice.example.test/v1')).toBe('voice.example.test')
  })
})

describe('the two settings of a dictation', () => {
  afterEach(() => {
    actions.setDictationLimits(DEFAULT_LIMITS)
    fleet.voice = NO_VOICE
    i18n.global.locale.value = 'en'
  })

  const rows = async (voice, limits = {}) => {
    actions.setDictationLimits(limits)
    fleet.voice = voice
    i18n.global.locale.value = 'fr'
    return renderToString(createSSRApp(VoiceSettings).use(i18n))
  }

  const pressed = (html) => [...html.matchAll(/aria-checked="true"[^>]*>([^<]*)</g)].map(([, text]) => text.trim())

  it('show the usual silence and length', async () => {
    const html = await rows(SERVER)
    expect(html).toContain('S’arrêter après un silence de')
    expect(html).toContain('Durée maximum')
    expect(pressed(html)).toEqual(expect.arrayContaining(['6 s', '5 min']))
    expect(html).not.toContain('Environ 19 Mo')
    expect(html).not.toContain('peut s’arrêter plus tôt')
  })

  it('warn of the size of ten minutes sent to a server', async () => {
    const html = await rows(SERVER, { longest: 600, silence: 10 })
    expect(pressed(html)).toEqual(expect.arrayContaining(['10 s', '10 min']))
    expect(html).toContain('Environ 19 Mo à envoyer : le service en ligne doit les accepter.')
  })

  it('warn that the speech service of a phone may stop sooner, and say no size there', async () => {
    const html = await rows({ ...SERVER, transcriber: 'device', choices: ['off', 'device', 'server'] }, { longest: 600 })
    expect(html).toContain('Le service vocal du téléphone peut s’arrêter plus tôt.')
    expect(html).not.toContain('Environ 19 Mo')
  })

  it('are not shown with voice to text off', async () => {
    expect(await rows({ ...SERVER, transcriber: 'off' })).not.toContain('Durée maximum')
  })
})

describe('the dictation of the preview', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it.each([
    [{ silence: 3, longest: 300 }, 1200 + 3000],
    [{ silence: 10, longest: 300 }, 1200 + 10000]
  ])('ends by itself %o after the words', async (limits, after) => {
    const api = createMockBackend('?voice=server')
    let heard = ''
    const done = api.dictate('en', {}, limits).then((text) => (heard = text))
    await vi.advanceTimersByTimeAsync(after - 100)
    expect(heard).toBe('')
    await vi.advanceTimersByTimeAsync(5000)
    await done
    expect(heard).toBe('run the tests again, then show me the diff')
  })
})

describe('what is said of free listening', () => {
  it.each([
    ['en', 'another window', 'ten minutes at most'],
    ['fr', 'autre fenêtre', 'dix minutes au plus']
  ])('says in %s that neither another window nor silence stops it', (language, window, longest) => {
    const sharing = i18n.global.t('privacy.sharing', {}, { locale: language })
    expect(sharing).toContain(window)
    expect(sharing).toContain(longest)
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

describe('the silence that sends a sentence in free listening', () => {
  afterEach(() => {
    actions.setDictationLimits(DEFAULT_LIMITS)
    fleet.voice = NO_VOICE
    i18n.global.locale.value = 'en'
  })

  const pressed = (html) => [...html.matchAll(/aria-checked="true"[^>]*>([^<]*)</g)].map(([, text]) => text.trim())

  async function shown(component, language, free, props) {
    actions.setDictationLimits({ free })
    fleet.voice = SERVER
    i18n.global.locale.value = language
    return renderToString(createSSRApp(component, props).use(i18n))
  }

  it('is offered in the settings, with the usual one and a half seconds', async () => {
    const html = await shown(VoiceSettings, 'fr', 1500)
    expect(html).toContain('>Écoute libre</h3>')
    expect(html).toContain('aria-label="Écoute libre: Envoyer après un silence de"')
    expect(pressed(html)).toEqual(expect.arrayContaining(['1,5 s']))
    expect(pressed(await shown(VoiceSettings, 'en', 3000))).toEqual(expect.arrayContaining(['3 s']))
  })

  it('is said before free listening starts', async () => {
    expect(await shown(FreeListeningDialog, 'fr', 1500)).toContain('après 1,5 s de silence')
    expect(await shown(FreeListeningDialog, 'en', 2000)).toContain('after 2 s of silence')
  })
})
