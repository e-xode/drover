import { createSSRApp } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { keepingTranscripts } from '../../src/backend'
import TranscriptsList from '../../src/components/TranscriptsList.vue'
import VoiceSettings from '../../src/components/VoiceSettings.vue'
import { i18n } from '../../src/i18n'
import { KEPT_MS, MOST_CHARACTERS, MOST_ENTRIES, createTranscripts, transcripts } from '../../src/shared/transcripts'
import { NO_VOICE } from '../../src/shared/voice'
import { fleet } from '../../src/stores/fleet'

const KEY = 'drover.transcripts'
const NOON = new Date(2027, 0, 2, 12, 0, 0).getTime()
const HOUR = 60 * 60 * 1000

function memory(entries = {}) {
  const kept = new Map(Object.entries(entries))
  return { kept, getItem: (key) => kept.get(key) ?? null, setItem: (key, value) => kept.set(key, String(value)), removeItem: (key) => kept.delete(key) }
}

function at(start = NOON, storage = memory()) {
  const clock = { now: start }
  return { clock, storage, ...createTranscripts(storage, () => clock.now) }
}

const textsOf = (list) => list.entries.value.map((entry) => entry.text)
const written = (storage) => JSON.parse(storage.kept.get(KEY) ?? '[]').map((entry) => entry.text)
const entry = (id, when, text) => ({ id, at: when, text })

afterEach(() => vi.restoreAllMocks())

describe('the transcripts kept on the device', () => {
  it('are cleaned, written with their time, and nothing empty is kept', () => {
    const list = at()
    for (const heard of [null, undefined, '', '  ', '\u200b']) {
      list.remember(heard)
    }
    expect(list.storage.kept.has(KEY)).toBe(false)
    list.remember(' run\nthe\u200b tests ')
    expect(JSON.parse(list.storage.kept.get(KEY))).toEqual([{ id: 1, at: NOON, text: 'run the tests' }])
  })

  it('go once they are 24 hours old, at a new text and when asked', () => {
    const list = at()
    list.remember('first')
    list.clock.now += HOUR
    list.remember('second')
    list.clock.now = NOON + KEPT_MS - 1
    list.purge()
    expect(textsOf(list)).toEqual(['first', 'second'])
    list.clock.now = NOON + KEPT_MS
    list.remember('third')
    expect(written(list.storage)).toEqual(['second', 'third'])
    list.clock.now += KEPT_MS
    list.purge()
    expect([textsOf(list), list.storage.kept.has(KEY)]).toEqual([[], false])
  })

  it('are read and purged at the first use', () => {
    const storage = memory({ [KEY]: JSON.stringify([entry(1, NOON - KEPT_MS, 'old'), entry(2, NOON - HOUR, 'recent')]) })
    const list = at(NOON, storage)
    list.purge()
    expect([textsOf(list), written(storage)]).toEqual([['recent'], ['recent']])
  })

  it('survive a clock moved back by less than 24 hours, and no further', () => {
    const list = at()
    list.remember('words')
    list.clock.now = NOON - HOUR
    list.purge()
    expect(textsOf(list)).toEqual(['words'])
    expect(list.byDay().map((group) => group.day)).toEqual(['today'])
    list.clock.now = NOON - KEPT_MS
    list.purge()
    expect(textsOf(list)).toEqual([])
  })

  it('are 500 at most, the oldest going first', () => {
    const list = at()
    for (let index = 0; index <= MOST_ENTRIES; index += 1) {
      list.remember(`text ${index}`)
    }
    expect([MOST_ENTRIES, list.entries.value.length, textsOf(list)[0], textsOf(list).at(-1)]).toEqual([500, 500, 'text 1', 'text 500'])
    expect(new Set(list.entries.value.map(({ id }) => id)).size).toBe(500)
  })

  it('hold 200,000 characters at most, the oldest going first', () => {
    const list = at()
    const long = (letter) => letter.repeat(MOST_CHARACTERS / 2)
    list.remember(long('a'))
    list.remember(long('b'))
    expect(list.entries.value.length).toBe(2)
    list.remember('c')
    expect([MOST_CHARACTERS, textsOf(list).map((text) => text[0])]).toEqual([200000, ['b', 'c']])
  })

  it.each([
    ['a text that is no list', '{"secret words"'],
    ['something else than a list', '{"text":"secret words"}'],
    ['entries that are none', '[null,1,{"id":1},{"id":"a","at":1,"text":"secret words"},{"id":2,"at":null,"text":"secret words"},{"id":3,"at":4,"text":7}]']
  ])('start again from %s, without quoting it', (name, kept) => {
    const said = vi.spyOn(console, 'error').mockImplementation(() => {})
    const list = at(NOON, memory({ [KEY]: kept }))
    list.remember('new')
    expect(textsOf(list)).toEqual(['new'])
    expect(JSON.stringify(said.mock.calls.map((call) => call.map(String)))).not.toContain('secret')
  })

  it('never throw where the storage is broken or full, and quote no word', () => {
    const said = vi.spyOn(console, 'error').mockImplementation(() => {})
    const refuse = () => {
      throw new Error('secret words')
    }
    const broken = at(NOON, { getItem: refuse, setItem: refuse, removeItem: refuse })
    expect(() => {
      broken.remember('secret words')
      broken.purge()
      broken.eraseAll()
    }).not.toThrow()
    const full = at(NOON, { ...memory(), setItem: refuse })
    full.remember('secret words')
    expect(textsOf(full)).toEqual(['secret words'])
    expect(said).toHaveBeenCalled()
    expect(JSON.stringify(said.mock.calls.map((call) => call.map(String)))).not.toContain('secret')
  })

  it('are all erased with their key', () => {
    const list = at()
    list.remember('one')
    list.eraseAll()
    expect([textsOf(list), list.storage.kept.has(KEY)]).toEqual([[], false])
  })

  it('are grouped by day, the newest first', () => {
    const list = at(NOON - 20 * HOUR)
    list.remember('last evening')
    list.clock.now = NOON - 2 * HOUR
    list.remember('this morning')
    list.clock.now = NOON
    list.remember('now')
    expect(list.byDay().map(({ day, entries }) => [day, entries.map((item) => item.text)])).toEqual([
      ['today', ['now', 'this morning']],
      ['yesterday', ['last evening']]
    ])
  })
})

describe('what feeds the transcripts', () => {
  function wrapped(answers = []) {
    const kept = []
    let events = null
    const chosen = {
      dictate: async () => answers.shift(),
      dictationCancel: async () => {},
      listenFreely: async (language, said) => (events = said)
    }
    return { kept, chosen, events: () => events, backend: keepingTranscripts(chosen, (text) => kept.push(text)) }
  }

  it('is the text of a dictation', async () => {
    const run = wrapped(['run the tests'])
    expect(await run.backend.dictate('en', {})).toBe('run the tests')
    expect(run.kept).toEqual(['run the tests'])
  })

  it('is each sentence of free listening, one ended by « annule » too, and no partial word', async () => {
    const run = wrapped()
    const heard = []
    await run.backend.listenFreely('en', { sentence: (text) => heard.push(text), partial: (text) => heard.push(text) })
    run.events().partial('run')
    run.events().sentence('run the tests')
    run.events().sentence('stop there annule')
    expect(run.kept).toEqual(['run the tests', 'stop there annule'])
    expect(heard).toEqual(['run', 'run the tests', 'stop there annule'])
  })

  it('is not a sentence the listening took for the reply it was reading', async () => {
    const run = wrapped()
    await run.backend.listenFreely('en', { sentence: (text) => (text === 'tests pass' ? 'echo' : false) })
    run.events().sentence('tests pass')
    run.events().sentence('run the tests')
    expect(run.kept).toEqual(['run the tests'])
  })

  it('is nothing of a dictation the user discards', async () => {
    let answer = null
    const kept = []
    const backend = keepingTranscripts({ dictate: () => new Promise((resolve) => (answer = resolve)), dictationCancel: async () => {} }, (text) => kept.push(text))
    const discarded = backend.dictate('en', {})
    await backend.dictationCancel()
    answer('thrown away')
    await discarded
    const next = backend.dictate('en', {})
    answer('kept again')
    await next
    expect(kept).toEqual(['kept again'])
  })

  it('keeps nothing of a dictation that brought no text', async () => {
    const list = at()
    const run = wrapped([null, ''])
    const backend = keepingTranscripts(run.chosen, list.remember)
    await backend.dictate('en', {})
    await backend.dictate('en', {})
    expect([textsOf(list), list.storage.kept.has(KEY)]).toEqual([[], false])
  })
})

describe('the list of the transcripts', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    vi.setSystemTime(NOON)
    i18n.global.locale.value = 'fr'
  })

  afterEach(() => {
    transcripts.eraseAll()
    fleet.voice = NO_VOICE
    i18n.global.locale.value = 'en'
    vi.useRealTimers()
  })

  const render = (component) => renderToString(createSSRApp(component).use(i18n))

  function filled() {
    vi.setSystemTime(NOON - 20 * HOUR)
    transcripts.remember('hier soir')
    vi.setSystemTime(NOON - 2 * HOUR)
    transcripts.remember('ce matin')
    vi.setSystemTime(NOON)
    transcripts.remember('à l’instant')
  }

  it('lists today then yesterday, the newest first, each with its time and a copy button', async () => {
    filled()
    const html = await render(TranscriptsList)
    const order = ['Gardées 24 heures, sur cet appareil seulement.', 'Aujourd’hui', '12:00', 'à l’instant', '10:00', 'ce matin', 'Hier', '16:00', 'hier soir', 'Tout effacer']
    const places = order.map((text) => html.indexOf(text))
    expect(places).not.toContain(-1)
    expect(places).toEqual([...places].sort((first, second) => first - second))
    expect(html.match(/aria-label="Copier"/g)).toHaveLength(3)
    expect(html).not.toContain('Effacer toutes les transcriptions ?')
  })

  it('says there is none, without a footer', async () => {
    const html = await render(TranscriptsList)
    expect(html).toContain('Aucune transcription depuis 24 heures.')
    expect(html).not.toContain('Tout effacer')
    expect(html).not.toContain('transcripts__actions')
  })

  it('is reached from Voice to text while it is on, or while entries remain', async () => {
    const row = /<button class="setting-link"[^>]*data-opens="transcripts"/
    expect(await render(VoiceSettings)).not.toMatch(row)
    fleet.voice = { transcriber: 'device', choices: ['off', 'device', 'server'], address: '', hasKey: false, refused: false }
    expect(await render(VoiceSettings)).toMatch(row)
    fleet.voice = NO_VOICE
    transcripts.remember('encore là')
    expect(await render(VoiceSettings)).toMatch(row)
  })
})
