import { createSSRApp } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { beforeEach, describe, expect, it } from 'vitest'
import SpeechSettings from '../../src/components/SpeechSettings.vue'
import en from '../../src/i18n/en.json'
import { i18n } from '../../src/i18n'
import { fleet } from '../../src/stores/fleet'

const rendered = async () => (await renderToString(createSSRApp(SpeechSettings).use(i18n))).replaceAll('&#39;', "'")
const speakers = (cancels) => ({ kind: 'speakers', cancels, name: 'Example speakers' })

describe('the times of the last exchange, in the settings', () => {
  it('shows the steps there are, in seconds, and the pieces as a count', async () => {
    i18n.global.locale.value = 'en'
    fleet.lastTimes = { enter: 240, turn: 12_000, pieces: 3 }
    const html = await rendered()
    expect(html).toContain(en.replies.times.title)
    expect(html).toContain('0.2 sec')
    expect(html).toContain('12.0 sec')
    expect(html).toMatch(new RegExp(`>${en.replies.times.pieces}</dt><dd class="speech__time"[^>]*>3</dd>`))
    expect(html).not.toContain(en.replies.times.transcription)
  })

  it('shows the tries as a count, and the end noticed in seconds', async () => {
    i18n.global.locale.value = 'en'
    fleet.lastTimes = { noticed: 400, tries: 3 }
    const html = await rendered()
    expect(html).toMatch(new RegExp(`>${en.replies.times.noticed}</dt><dd class="speech__time"[^>]*>0.4 sec</dd>`))
    expect(html).toMatch(new RegExp(`>${en.replies.times.tries}</dt><dd class="speech__time"[^>]*>3</dd>`))
  })

  it('shows nothing once the listening is over', async () => {
    fleet.lastTimes = null
    expect(await rendered()).not.toContain(en.replies.times.title)
  })
})

describe('stopping the reading, in the settings', () => {
  beforeEach(() => {
    fleet.speech = { ...fleet.speech, voice: 'server' }
    fleet.voice = { ...fleet.voice, transcriber: 'server' }
    fleet.interrupting = { on: true, checks: {} }
    fleet.lastReading = null
  })

  it('offers the check of speakers whose echo is cancelled', async () => {
    fleet.output = speakers(true)
    const html = await rendered()
    expect(html).toContain(en.replies.check)
    expect(html).not.toContain(en.replies.noCancel)
  })

  it('says that speakers whose echo is not cancelled need a headset or the button', async () => {
    fleet.output = speakers(false)
    fleet.lastReading = { why: 'unchecked' }
    const html = await rendered()
    expect(html).toContain(en.replies.noCancel)
    expect(html).not.toContain(en.replies.check)
    expect(html).not.toContain(en.replies.why.unchecked)
  })

  it('says neither with a headset, or when it is off', async () => {
    fleet.output = { kind: 'headset', cancels: false, name: 'Example headset' }
    expect(await rendered()).not.toContain(en.replies.noCancel)
    fleet.output = speakers(false)
    fleet.interrupting = { on: false, checks: {} }
    const html = await rendered()
    expect(html).not.toContain(en.replies.noCancel)
    expect(html).not.toContain(en.replies.check)
  })
})
