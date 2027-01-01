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
