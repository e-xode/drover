import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createMockBackend } from '../../src/backend/mock'

const TAB = 'drv_api_claude_1'

async function after(promise) {
  const settled = promise.then(
    (value) => ({ value }),
    (error) => ({ code: error.code })
  )
  await vi.advanceTimersByTimeAsync(60_000)
  return settled
}

describe('spoken replies in the preview', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it('start off, and keep no key when the server moves', async () => {
    expect((await after(createMockBackend('').speechGet())).value).toMatchObject({ voice: 'off', hasKey: false })
    const backend = createMockBackend('?speech=server')
    expect((await after(backend.speechAddress({ address: 'https://other.example.test/v1/', model: 'tts-1', name: '' }))).value).toMatchObject({
      address: 'https://other.example.test/v1',
      model: 'tts-1',
      hasKey: false
    })
  })

  it.each([
    ['?speech=refused', 'voice_key_refused'],
    ['?speech=unreachable', 'voice_unreachable']
  ])('refuse the test and the sound with %s', async (query, code) => {
    const backend = createMockBackend(query)
    expect(await after(backend.speechTest())).toEqual({ code })
    expect(await after(backend.speechFetch('Done.', 'en'))).toEqual({ code })
  })

  it('give a sound as long as the text', async () => {
    const backend = createMockBackend('?speech=server')
    const short = (await after(backend.speechFetch('Done.', 'en'))).value
    const long = (await after(backend.speechFetch('Done. '.repeat(20), 'en'))).value
    expect(long.byteLength).toBeGreaterThan(short.byteLength)
    expect(new TextDecoder().decode(short.slice(0, 4))).toBe('RIFF')
  })

  it.each([
    ['?reply=text', 'take', 'I fixed the export'],
    ['?reply=code', 'take', '```js']
  ])('answer %s', async (query, action, start) => {
    expect((await after(createMockBackend(query).tabReply('m1', TAB, action))).value).toContain(start)
  })

  it('answer nothing, late, or refuse', async () => {
    expect((await after(createMockBackend('?reply=none').tabReply('m1', TAB, 'take'))).value).toBeNull()
    const late = createMockBackend('?reply=late')
    expect((await after(late.tabReply('m1', TAB, 'take'))).value).toBeNull()
    expect((await after(late.tabReply('m1', TAB, 'take'))).value).not.toBeNull()
    expect(await after(createMockBackend('?reply=engine').tabReply('m1', TAB, 'arm'))).toEqual({ code: 'reply_engine' })
    expect((await after(createMockBackend('?reply=engine').tabReply('m1', TAB, 'off'))).value).toBeNull()
  })

  it('offer the hook of Claude, absent until it is installed, and not with an older engine', async () => {
    const claude = (listed) => listed.hooks.find((hook) => hook.agent === 'claude')
    const usual = (await after(createMockBackend('').hooksList('m1'))).value
    expect([usual.replies, claude(usual).standing]).toEqual([true, 'absent'])
    const older = createMockBackend('?hooks=older')
    const listed = (await after(older.hooksList('m1'))).value
    expect([listed.replies, claude(listed)]).toEqual([false, undefined])
    await after(older.engineUpdate('m1'))
    expect((await after(older.hooksList('m1'))).value.replies).toBe(true)
  })

  it('offer an update to an engine that is behind, until it is done', async () => {
    const behind = createMockBackend('?hooks=behind')
    const listed = (await after(behind.hooksList('m1'))).value
    expect([listed.replies, listed.behind]).toEqual([true, true])
    await after(behind.engineUpdate('m1'))
    expect((await after(behind.hooksList('m1'))).value.behind).toBe(false)
    expect((await after(createMockBackend('').hooksList('m1'))).value.behind).toBe(false)
  })
})

describe('stopping the reading by voice in the preview', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it.each([
    ['', { kind: 'unknown', cancels: false, name: '' }],
    ['?output=headset', { kind: 'headset', cancels: true, name: 'Example headset' }],
    ['?output=speakers', { kind: 'speakers', cancels: true, name: 'Example speakers' }],
    ['?output=uncancelled', { kind: 'speakers', cancels: false, name: 'Example speakers' }]
  ])('gives the output of %s', async (query, output) => {
    expect((await after(createMockBackend(query).voiceOutput())).value).toEqual(output)
  })

  async function watched(query, watch = 'reading') {
    const backend = createMockBackend(query)
    const told = []
    const events = Object.fromEntries(['ready', 'watched', 'interrupted', 'sentence'].map((name) => [name, (...args) => told.push([name, ...args])]))
    backend.speechSpeak('I fixed the export: it wrote nothing when the list was empty.', 'en')
    const ended = backend.listenFreely('en', events, { watch }).then(
      (value) => value,
      (error) => error.code
    )
    await vi.advanceTimersByTimeAsync(30_000)
    await backend.listenFreelyStop()
    return { told, names: told.map(([name]) => name), outcome: await ended }
  }

  const ONLINE = '?output=headset&voice=server'

  it('hears a voice and goes on with a sentence for a reading, and ends a check', async () => {
    const online = await watched(`${ONLINE}&interrupt=voice`)
    expect(online.names).toEqual(['ready', 'watched', 'watched', 'interrupted', 'sentence'])
    expect(online.told.at(-1)).toEqual(['sentence', 'run the tests again, then show me the diff'])
    const phone = await watched(`${ONLINE}&interrupt=voice`, 'check')
    expect(phone.names).not.toContain('sentence')
    expect(phone.outcome).toBe('stopped')
  })

  it('hears its own voice with « echo »', async () => {
    const echo = await watched(`${ONLINE}&interrupt=echo`)
    expect(echo.told.at(-1)).toEqual(['sentence', 'I fixed the export: it wrote nothing when the list was empty.'])
  })

  it('hears too little with « short », and refuses the watch with « refused »', async () => {
    const short = await watched(`${ONLINE}&interrupt=short`)
    expect(short.told).toEqual([['ready'], ['watched', 0], ['watched', 300]])
    expect((await watched(`${ONLINE}&interrupt=refused`)).outcome).toBe('microphone_unavailable')
  })
})
