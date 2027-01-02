import { createSSRApp } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import ServerLink from '../../src/components/ServerLink.vue'
import SpeechSettings from '../../src/components/SpeechSettings.vue'
import en from '../../src/i18n/en.json'
import { i18n } from '../../src/i18n'
import { checkKey } from '../../src/shared/interrupting'
import { NO_SPEECH, NO_VOICE } from '../../src/shared/voice'
import { fleet } from '../../src/stores/fleet'

const readable = (html) => html.replaceAll('&#39;', "'")
const rendered = async (page = '') => readable(await renderToString(createSSRApp(SpeechSettings, { page }).use(i18n)))
const speakers = (cancels) => ({ kind: 'speakers', cancels, name: 'Example speakers' })

describe('the times of the last exchange, in the settings', () => {
  it('shows the steps there are, in seconds, and the pieces as a count', async () => {
    i18n.global.locale.value = 'en'
    fleet.lastTimes = { enter: 240, turn: 12_000, pieces: 3 }
    const html = await rendered('times')
    expect(html).toContain('0.2 sec')
    expect(html).toContain('12.0 sec')
    expect(html).toMatch(new RegExp(`>${en.replies.times.pieces}</dt><dd class="speech__time"[^>]*>3</dd>`))
    expect(html).not.toContain(en.replies.times.transcription)
  })

  it('shows the tries as a count, and the end noticed in seconds', async () => {
    i18n.global.locale.value = 'en'
    fleet.lastTimes = { noticed: 400, tries: 3 }
    const html = await rendered('times')
    expect(html).toMatch(new RegExp(`>${en.replies.times.noticed}</dt><dd class="speech__time"[^>]*>0.4 sec</dd>`))
    expect(html).toMatch(new RegExp(`>${en.replies.times.tries}</dt><dd class="speech__time"[^>]*>3</dd>`))
  })

  it('shows only their row on the main page', async () => {
    i18n.global.locale.value = 'en'
    fleet.lastTimes = { enter: 240 }
    const html = await rendered()
    expect(html).toMatch(/data-opens="times"/)
    expect(html).toContain(en.replies.times.title)
    expect(html).not.toContain(en.replies.times.enter)
    expect(html).not.toContain('0.2 sec')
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

describe('the rest of the page of the spoken replies', () => {
  beforeEach(() => {
    i18n.global.locale.value = 'en'
    fleet.speech = { ...NO_SPEECH, voice: 'server', choices: ['off', 'device', 'server'], address: 'https://speech.example.test/v1', hasKey: true }
    fleet.voice = { ...NO_VOICE, transcriber: 'server' }
    fleet.interrupting = { on: true, checks: {} }
    fleet.output = speakers(true)
    fleet.lastReading = null
    fleet.lastTimes = null
  })

  afterEach(() => {
    fleet.speech = NO_SPEECH
    fleet.voice = NO_VOICE
    fleet.output = { kind: 'unknown', cancels: false, name: '' }
  })

  it('says that a check failed, and lets it be run again', async () => {
    fleet.interrupting = { on: true, checks: { [checkKey('server', fleet.output)]: 'failed' } }
    const html = await rendered()
    expect(html).toContain('speech__checked--failed')
    expect(html).toContain(en.replies.checkFailed)
    const button = html.match(new RegExp(`<button[^>]*aria-label="${en.replies.check}"[^>]*>`))[0]
    expect(button).not.toContain('disabled')
  })

  it('says how the last reading ended', async () => {
    fleet.lastReading = { why: 'short', ms: 200 }
    expect(await rendered()).toContain(en.replies.why.short.replace('{ms}', '200'))
  })

  it('says that no reply is read without dictation', async () => {
    expect(await rendered()).not.toContain(en.replies.noDictation)
    fleet.voice = { ...NO_VOICE }
    expect(await rendered()).toContain(en.replies.noDictation)
  })

  it('keeps what leaves the device readable on the main page', async () => {
    const html = await rendered()
    for (const said of [en.replies.hint, en.replies.hintServer, en.replies.interruptHint, en.replies.checkHint]) {
      expect(html).toContain(said)
    }
    expect(html).not.toContain('type="password"')
  })

  it.each([
    [{ address: '', hasKey: false }, en.settings.voice.noAddress],
    [{ hasKey: false }, en.settings.voice.noKey],
    [{ refused: true }, en.settings.voice.test.voice_key_refused],
    [{}, en.replies.hintServer]
  ])('says on the row of the server what %o means', async (change, said) => {
    fleet.speech = { ...fleet.speech, ...change }
    expect(await rendered()).toContain(said)
  })

  it.each([
    [{ address: '', hasKey: false }, '', [['settings.voice.noAddress', false]]],
    [{ hasKey: false }, '', [['settings.voice.noKey', false]]],
    [{}, 'voice_key_refused', [['settings.voice.test.voice_key_refused', true]]],
    [{}, 'voice_paused', [['settings.voice.test.voice_paused', true]]],
    [{}, 'voice_unreachable', [['replies.hintServer', false], ['settings.voice.test.voice_unreachable', true]]],
    [{}, 'ok', [['replies.hintServer', false]]]
  ])('writes the row of the reply server for %o and « %s »', async (change, testState, lines) => {
    const props = { name: en.replies.server, opens: 'replyServer', address: fleet.speech.address, hasKey: true, testState, sent: 'replies.hintServer', ...change }
    const html = await renderToString(createSSRApp(ServerLink, props).use(i18n))
    const shown = [...html.matchAll(/<span class="(server-link__line[^"]*)"[^>]*>([^<]*)</g)].map(([, names, text]) => [readable(text), names.includes('--failed')])
    expect(shown).toEqual(lines.map(([key, failed]) => [i18n.global.t(key), failed]))
  })
})
