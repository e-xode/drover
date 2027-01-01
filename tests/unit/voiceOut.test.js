import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createPlayer } from '../../src/shared/player'
import { piecesOf } from '../../src/shared/spokenText'
import { createVoiceOut } from '../../src/shared/voiceOut'

const FETCH_MS = 100
const SPEAK_MS = 1000
const REPLY = [1, 2, 3, 4, 5, 6].map((number) => `This is the sentence with the number ${number}.`).join(' ')
const [ONE, TWO, THREE] = piecesOf(REPLY)

const flush = () => vi.advanceTimersByTimeAsync(0)
const pass = (ms) => vi.advanceTimersByTimeAsync(ms)

function fakeContext(events) {
  return {
    destination: {},
    resume: async () => {},
    suspend: async () => events.push(['suspend']),
    decodeAudioData: async (bytes) => ({ duration: SPEAK_MS / 1000, text: bytes.text }),
    createBufferSource() {
      let timer = null
      const source = {
        onended: null,
        connect: () => {},
        start: () => {
          events.push(['sound', source.buffer.text])
          timer = setTimeout(() => source.onended?.(), SPEAK_MS)
        },
        stop: () => clearTimeout(timer)
      }
      return source
    }
  }
}

function setup({ failing = '', cancelMs = 0 } = {}) {
  const events = []
  const open = new Set()
  let most = 0
  const api = {
    async speechFetch(text) {
      events.push(['fetch', text])
      open.add(text)
      most = Math.max(most, open.size)
      await new Promise((resolve) => setTimeout(resolve, FETCH_MS))
      open.delete(text)
      if (text === failing) {
        throw { code: 'voice_failed' }
      }
      return { text }
    },
    async speechCancel() {
      await new Promise((resolve) => setTimeout(resolve, cancelMs))
      events.push(['cancel'])
    },
    speechSpeak: async (text) => events.push(['speak', text]),
    speechHush: async () => events.push(['hush'])
  }
  const context = fakeContext(events)
  const voice = createVoiceOut(api, createPlayer(() => context))
  const of = (name) => events.filter(([event]) => event === name).map(([, text]) => text)
  const prepared = async (text = REPLY) => {
    const made = voice.utterance('server', text, 'en')
    await pass(FETCH_MS)
    return made
  }
  return { voice, events, of, prepared, most: () => most }
}

function playing(utterance) {
  const outcome = { done: false, failures: [] }
  utterance.play().then(
    () => (outcome.done = true),
    (err) => outcome.failures.push(err.code)
  )
  return outcome
}

beforeEach(() => vi.useFakeTimers())
afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

describe('the voice of the server, in pieces', () => {
  it('fetches the first piece only until it is played', async () => {
    const world = setup()
    await world.prepared()
    await pass(60_000)
    expect(world.of('fetch')).toEqual([ONE])
    expect(world.of('sound')).toEqual([])
  })

  it('fetches one piece ahead, one request at a time, and plays them in order', async () => {
    const world = setup()
    const outcome = playing(await world.prepared())
    await flush()
    expect(world.of('fetch')).toEqual([ONE, TWO])
    await pass(SPEAK_MS - 1)
    expect(world.of('fetch')).toEqual([ONE, TWO])
    await pass(1)
    expect(world.of('fetch')).toEqual([ONE, TWO, THREE])
    await pass(60_000)
    expect(outcome.done).toBe(true)
    expect(world.of('sound').join(' ')).toBe(REPLY)
    expect(world.events.filter(([name]) => name === 'suspend')).toHaveLength(1)
    expect(world.events.at(-1)).toEqual(['suspend'])
    expect(world.most()).toBe(1)
    expect(world.of('cancel')).toEqual([])
  })

  it('cancels the fetch when stopped during a later piece, and ends only after the cancel', async () => {
    const world = setup({ cancelMs: 500 })
    const utterance = await world.prepared()
    const outcome = playing(utterance)
    await pass(SPEAK_MS)
    expect(world.of('sound')).toEqual([ONE, TWO])
    utterance.stop()
    await pass(499)
    expect(outcome.done).toBe(false)
    await pass(1)
    expect(outcome.done).toBe(true)
    expect(world.events.filter(([name]) => name === 'cancel')).toHaveLength(1)
    const next = playing(await world.prepared('A next reply.'))
    await pass(60_000)
    expect(next.done).toBe(true)
    expect(world.of('sound')).toEqual([ONE, TWO, 'A next reply.'])
    expect(world.of('fetch')).toEqual([ONE, TWO, THREE, 'A next reply.'])
    expect(world.events.filter(([name]) => name === 'cancel')).toHaveLength(1)
  })

  it('cancels nothing when stopped while nothing is fetched', async () => {
    const world = setup()
    const utterance = await world.prepared()
    const outcome = playing(utterance)
    await pass(FETCH_MS)
    await utterance.stop()
    await flush()
    expect(outcome.done).toBe(true)
    expect(world.of('cancel')).toEqual([])
    expect(world.of('fetch')).toEqual([ONE, TWO])
  })

  it('lets the current sound finish when a piece fails, then fails once', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const world = setup({ failing: TWO })
    const outcome = playing(await world.prepared())
    await pass(SPEAK_MS - 1)
    expect(outcome.failures).toEqual([])
    await pass(60_000)
    expect(outcome.failures).toEqual(['voice_failed'])
    expect(world.of('sound')).toEqual([ONE])
    expect(world.of('fetch')).toEqual([ONE, TWO])
  })

  it('leaves the whole text to the voice of the device', async () => {
    const world = setup()
    const utterance = await world.voice.utterance('device', REPLY, 'en')
    await utterance.play()
    await utterance.stop()
    expect(world.events).toEqual([['speak', REPLY], ['hush']])
  })
})
