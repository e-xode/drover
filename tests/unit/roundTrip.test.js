import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ECHO } from '../../src/shared/echo'
import { createRoundTrip } from '../../src/shared/roundTrip'
import { createFleetActions } from '../../src/stores/fleet'

function setup() {
  let time = 0
  const noted = []
  const trip = createRoundTrip((times) => noted.push(times), () => time)
  const after = (ms) => (time += ms)
  const handled = []
  let answer = ''
  const events = trip.heard({
    transcribing: () => {},
    sentence: (text) => {
      handled.push(text)
      return answer
    }
  })
  const answering = (value) => (answer = value)
  return { trip, events, noted, after, answering, handled, last: () => noted.at(-1) }
}

const taking = (world, text, ms) =>
  world.trip.reply(async () => {
    world.after(ms)
    return text
  })('tab', 'take')

const speaker = (world, pieces) => ({
  cancel: async () => {},
  wake: () => {},
  async utterance() {
    world.after(pieces ? 300 : 0)
    return {
      pieces,
      stop: async () => {},
      play: async (started = () => {}) => {
        world.after(50)
        started()
      }
    }
  }
})

const reading = (world, doneAt, answer, ms = 100) =>
  world.trip.reply(
    async () => {
      world.after(ms)
      if (answer instanceof Error) {
        throw answer
      }
      return answer
    },
    () => doneAt
  )('tab', 'take')

async function sent(world) {
  world.events.transcribing(true)
  world.after(700)
  world.events.transcribing(false)
  world.events.sentence('run the tests')
  world.after(200)
  await world.trip.submit(async () => true)('tab')
}

describe('the times of the last exchange', () => {
  beforeEach(() => vi.restoreAllMocks())

  it('times every step of an exchange with a server, in numbers only', async () => {
    const world = setup()
    const stored = vi.fn()
    vi.stubGlobal('localStorage', { getItem: () => null, setItem: stored })
    await sent(world)
    world.after(4000)
    await taking(world, 'All tests pass.', 100)
    const utterance = await world.trip.voice(speaker(world, 3)).utterance('server', 'All tests pass.', 'en')
    world.after(500)
    await utterance.play()
    expect(world.last()).toEqual({ transcription: 700, enter: 200, turn: 4000, fetch: 100, sound: 300, pieces: 3, wait: 550 })
    expect(world.noted.flatMap((times) => Object.values(times)).every((value) => typeof value === 'number')).toBe(true)
    expect(stored).not.toHaveBeenCalled()
    vi.unstubAllGlobals()
  })

  it('splits the turn at the end it was told of, from what it took to notice it and fetch the reply', async () => {
    const world = setup()
    await sent(world)
    const ended = world.after(3000)
    world.after(400)
    await reading(world, ended, 'All tests pass.')
    expect(world.last()).toEqual({ transcription: 700, enter: 200, turn: 3000, noticed: 400, fetch: 100 })
  })

  it('counts the tries that found no reply yet, and keeps their pauses in the fetch', async () => {
    const world = setup()
    await sent(world)
    const ended = world.after(3000)
    world.after(400)
    await reading(world, ended, '')
    world.after(700)
    await reading(world, ended, '')
    expect(world.last()).not.toHaveProperty('fetch')
    world.after(2000)
    await reading(world, ended, 'Done.')
    expect(world.last()).toMatchObject({ turn: 3000, noticed: 400, fetch: 3000, tries: 3 })
  })

  it('counts a try that failed', async () => {
    const world = setup()
    await sent(world)
    const ended = world.after(3000)
    await expect(reading(world, ended, new Error('timeout'))).rejects.toThrow('timeout')
    world.after(700)
    await reading(world, ended, 'Done.')
    expect(world.last()).toMatchObject({ noticed: 0, fetch: 900, tries: 2 })
  })

  it('counts from the latest end it was told of', async () => {
    const world = setup()
    await sent(world)
    await reading(world, world.after(1000), '')
    const ended = world.after(2000)
    world.after(300)
    await reading(world, ended, 'Done.')
    expect(world.last()).toMatchObject({ turn: 3100, noticed: 300, fetch: 100 })
    expect(world.last()).not.toHaveProperty('tries')
  })

  it('keeps the figures of the take when the end it was told of is older than Enter', async () => {
    const world = setup()
    const ended = world.after(10)
    await sent(world)
    world.after(4000)
    await reading(world, ended, 'Done.')
    expect(world.last()).toEqual({ transcription: 700, enter: 200, turn: 4000, fetch: 100 })
  })

  it('leaves out the steps that the voices of the device do not have', async () => {
    const world = setup()
    world.events.sentence('run the tests')
    await world.trip.submit(async () => true)('tab')
    await taking(world, 'Done.', 100)
    const utterance = await world.trip.voice(speaker(world)).utterance('device', 'Done.', 'en')
    await utterance.play()
    expect(Object.keys(world.last())).toEqual(['enter', 'turn', 'fetch', 'wait'])
  })

  it('times only the first utterance that follows the reply', async () => {
    const world = setup()
    await sent(world)
    const voice = world.trip.voice(speaker(world, 1))
    await voice.utterance('server', 'Claude is waiting.', 'en')
    expect(world.last()).not.toHaveProperty('sound')
    await taking(world, '', 10)
    expect(world.last()).not.toHaveProperty('fetch')
    await taking(world, 'Done.', 100)
    await voice.utterance('server', 'Done.', 'en')
    const count = world.noted.length
    await (await voice.utterance('server', 'Claude is waiting.', 'en')).play()
    expect(world.noted).toHaveLength(count)
  })

  it('returns the answer of the handler, and starts no exchange for an echo or a stale sentence', () => {
    const world = setup()
    world.answering(ECHO)
    expect(world.events.sentence('the reply read aloud')).toBe(ECHO)
    world.answering(false)
    expect(world.events.sentence('too late')).toBe(false)
    expect(world.handled).toEqual(['the reply read aloud', 'too late'])
    expect(world.noted).toEqual([])
  })

  it('times no Enter that was not pressed', async () => {
    const world = setup()
    world.events.sentence('run the tests')
    await expect(world.trip.submit(async () => false)('tab')).resolves.toBe(false)
    await taking(world, 'An older reply.', 100)
    expect(world.last()).toEqual({})
  })

  it('erases them at the end of the listening, and lets nothing late bring them back', async () => {
    const world = setup()
    world.trip.end()
    expect(world.noted).toEqual([])
    world.events.sentence('run the tests')
    let pressed
    const submitting = world.trip.submit(() => new Promise((resolve) => (pressed = resolve)))('tab')
    world.trip.end()
    expect(world.last()).toBeNull()
    pressed(true)
    await submitting
    await taking(world, 'Done.', 100)
    expect(world.last()).toBeNull()
  })

  it('are kept in the store of the fleet', () => {
    const state = {}
    const actions = createFleetActions({}, state)
    actions.noteTimes({ enter: 200 })
    expect(state.lastTimes).toEqual({ enter: 200 })
    actions.noteTimes(null)
    expect(state.lastTimes).toBeNull()
  })
})
