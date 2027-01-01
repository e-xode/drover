import { createSSRApp, reactive } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { afterEach, describe, expect, it, vi } from 'vitest'
import SoundSettings from '../../src/components/SoundSettings.vue'
import { i18n } from '../../src/i18n'
import { DEFAULT_SOUNDS, SOUNDS, audible, plays, readSoundSettings, withStartSound } from '../../src/shared/sounds'
import { actions, createFleetActions, fleet } from '../../src/stores/fleet'

function memory(entries = {}) {
  const kept = new Map(Object.entries(entries))
  return { getItem: (key) => kept.get(key) ?? null, setItem: (key, value) => kept.set(key, String(value)), removeItem: (key) => kept.delete(key), kept }
}

function fakeCues() {
  const done = []
  return { done, wake: () => done.push('wake'), play: async (name, hush) => {
    await hush?.(name)
    done.push(name)
  }, rest: async () => done.push('rest') }
}

afterEach(() => vi.restoreAllMocks())

describe('the sounds kept on the device', () => {
  it('are all on until some are turned off', () => {
    expect(readSoundSettings(memory())).toEqual({ on: true, off: [] })
  })

  it.each(['nonsense', 'null', '{"on":"no","off":"sent"}', '{"off":["other"]}'])('are all on when the value kept is %s', (value) => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    expect(readSoundSettings(memory({ 'drover.sounds': value }))).toEqual(DEFAULT_SOUNDS)
  })

  it('are written and read back', () => {
    const storage = memory()
    const state = reactive({ sounds: readSoundSettings(storage) })
    const own = createFleetActions({}, state, storage)
    own.setSounds({ off: ['sent'] })
    own.setSounds({ on: false })
    expect(state.sounds).toEqual({ on: false, off: ['sent'] })
    expect(readSoundSettings(storage)).toEqual({ on: false, off: ['sent'] })
  })

  it('play unless they, or all of them, are off', () => {
    expect([plays({ on: true, off: ['sent'] }, 'sent'), plays({ on: true, off: ['sent'] }, 'start'), plays({ on: false, off: [] }, 'start')]).toEqual([false, true, false])
    expect([plays({ on: true, off: SOUNDS }, 'other'), plays({ on: false, off: [] }, 'other')]).toEqual([true, false])
  })

  it('are asked again at each sound of free listening', async () => {
    const played = []
    let settings = { on: true, off: [] }
    const play = audible(async (name) => played.push(name), () => settings)
    await play('sent')
    settings = { on: true, off: ['sent'] }
    await play('sent')
    await play('ended')
    settings = { on: false, off: [] }
    await play('ended')
    expect(played).toEqual(['sent', 'ended'])
  })
})

describe('the beep at the start of a recording', () => {
  async function dictation(settings, { records = true, awake = false } = {}) {
    const cues = fakeCues()
    const outcome = await withStartSound(
      cues,
      settings,
      async (began = () => cues.done.push('silence')) => {
        cues.done.push('asked')
        if (records) {
          await began()
        }
        return 'kept'
      },
      () => awake,
      async (name) => cues.done.push(`hush ${name}`)
    )
    return [outcome, cues.done]
  }

  it('is woken by the tap, played once the microphone records, then the output rests', async () => {
    expect(await dictation(DEFAULT_SOUNDS)).toEqual(['kept', ['wake', 'asked', 'hush start', 'start', 'rest']])
  })

  it('is not played when nothing records', async () => {
    expect((await dictation(DEFAULT_SOUNDS, { records: false }))[1]).toEqual(['wake', 'asked', 'rest'])
  })

  it('rests the output only after the beep, even when the dictation ends first', async () => {
    const cues = fakeCues()
    await withStartSound(cues, DEFAULT_SOUNDS, async (began) => void began(), () => false, async () => {})
    expect(cues.done).toEqual(['wake', 'start', 'rest'])
  })

  it('leaves the output alone while free listening is on', async () => {
    expect((await dictation(DEFAULT_SOUNDS, { awake: true }))[1]).toEqual(['wake', 'asked', 'hush start', 'start'])
  })

  it.each([
    [{ on: true, off: ['start'] }],
    [{ on: false, off: [] }]
  ])('opens no output with %o', async (settings) => {
    expect((await dictation(settings))[1]).toEqual(['asked', 'silence'])
  })
})

describe('the page of the sounds', () => {
  async function page(change) {
    actions.setSounds(change)
    i18n.global.locale.value = 'fr'
    const html = await renderToString(createSSRApp(SoundSettings).use(i18n))
    return [...html.matchAll(/<button[^>]*role="switch"[^>]*>/g)].map(([tag]) => [tag.match(/aria-label="([^"]*)"/)[1], tag.includes('aria-checked="true"'), / disabled/.test(tag)]).concat([[html.match(/aria-label="Écouter/g).length, html.match(/<button[^>]*data-tip="Écouter[^>]*disabled/) === null]])
  }

  afterEach(() => actions.setSounds(DEFAULT_SOUNDS))

  it('has one switch for all, then one and a play button for each sound', async () => {
    expect(await page({ on: true, off: ['sent'] })).toEqual([
      ['Tous les sons', true, false],
      ['Début de l’enregistrement', true, false],
      ['Message envoyé', false, false],
      ['Dictée abandonnée', true, false],
      ['Message non envoyé', true, false],
      ['Écoute libre arrêtée sans vous', true, false],
      [5, true]
    ])
  })

  it('disables the five switches when all are off, and keeps the play buttons', async () => {
    const rows = await page({ on: false, off: [] })
    expect(rows.slice(0, -1).map(([, on, disabled]) => [on, disabled])).toEqual([[false, false], ...SOUNDS.map(() => [true, true])])
    expect(rows.at(-1)).toEqual([5, true])
    expect(fleet.sounds.off).toEqual([])
  })
})
