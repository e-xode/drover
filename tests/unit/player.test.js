import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createPlayer } from '../../src/shared/player'

function fakeContext() {
  const context = {
    events: [],
    sources: [],
    decoded: null,
    destination: {},
    resume: async () => context.events.push('resume'),
    suspend: async () => context.events.push('suspend'),
    decodeAudioData: () => context.decoded ?? Promise.resolve({ duration: 1 }),
    createBufferSource() {
      const source = {
        connect: () => {},
        start: () => context.events.push('start'),
        stop: () => context.events.push('stop'),
        onended: null
      }
      context.sources.push(source)
      return source
    }
  }
  return context
}

const flush = () => vi.advanceTimersByTimeAsync(0)

describe('the sound of the server', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it('plays to its end, then lets the audio rest', async () => {
    const context = fakeContext()
    const player = createPlayer(() => context)
    let ended = false
    player.play(new ArrayBuffer(1)).then(() => (ended = true))
    await flush()
    expect(ended).toBe(false)
    context.sources[0].onended()
    await flush()
    expect(ended).toBe(true)
    expect(context.events).toEqual(['resume', 'start', 'stop', 'suspend'])
  })

  it('says once that the first sound has started, and nothing for a sound stopped before it', async () => {
    const context = fakeContext()
    const player = createPlayer(() => context)
    const started = vi.fn()
    const pieces = [new ArrayBuffer(1), null]
    player.play(new ArrayBuffer(1), async () => pieces.shift(), started)
    expect(started).not.toHaveBeenCalled()
    await flush()
    expect(started).toHaveBeenCalledTimes(1)
    context.sources[0].onended()
    await flush()
    context.sources[1].onended()
    await flush()
    expect(started).toHaveBeenCalledTimes(1)
    const playing = player.play(new ArrayBuffer(1), undefined, started)
    player.stop()
    await playing
    expect(started).toHaveBeenCalledTimes(1)
  })

  it('does not wait for ever for an end that never comes', async () => {
    const context = fakeContext()
    let ended = false
    createPlayer(() => context)
      .play(new ArrayBuffer(1))
      .then(() => (ended = true))
    await vi.advanceTimersByTimeAsync(3000)
    expect(ended).toBe(true)
  })

  it('is cut at once when stopped', async () => {
    const context = fakeContext()
    const player = createPlayer(() => context)
    let ended = false
    player.play(new ArrayBuffer(1)).then(() => (ended = true))
    await flush()
    player.stop()
    await flush()
    expect(ended).toBe(true)
    expect(context.events).toContain('stop')
  })

  it('never starts a sound stopped while it was being decoded', async () => {
    const context = fakeContext()
    let decode
    context.decoded = new Promise((resolve) => (decode = resolve))
    const player = createPlayer(() => context)
    const playing = player.play(new ArrayBuffer(1))
    await flush()
    player.stop()
    decode({ duration: 1 })
    await playing
    expect(context.events).not.toContain('start')
  })

  it('stops a sound whose end never came, so that it cannot come back with the next one, and leaves nothing running', async () => {
    const context = fakeContext()
    createPlayer(() => context).play(new ArrayBuffer(1))
    await vi.advanceTimersByTimeAsync(3000)
    expect(context.events).toEqual(['resume', 'start', 'stop', 'suspend'])
    expect(vi.getTimerCount()).toBe(0)
  })

  it.each([
    ['a tap or another tab', async (player) => player.stop()],
    ['its own end', async (player, context) => context.sources[0].onended()]
  ])('rests after %s', async (name, cut) => {
    const context = fakeContext()
    const player = createPlayer(() => context)
    const playing = player.play(new ArrayBuffer(1))
    await flush()
    await cut(player, context)
    await playing
    expect(context.events.at(-1)).toBe('suspend')
    expect(vi.getTimerCount()).toBe(0)
  })

  it('rests after a sound that cannot be decoded', async () => {
    const context = fakeContext()
    context.decoded = Promise.reject(new Error('not a sound'))
    context.decoded.catch(() => {})
    await expect(createPlayer(() => context).play(new ArrayBuffer(1))).rejects.toThrow('not a sound')
    expect(context.events).toEqual(['resume', 'suspend'])
  })

  it('leaves the audio to the sound that took over', async () => {
    const context = fakeContext()
    const player = createPlayer(() => context)
    const first = player.play(new ArrayBuffer(1))
    await flush()
    player.play(new ArrayBuffer(1))
    await first
    await flush()
    expect(context.events).toEqual(['resume', 'start', 'stop', 'resume', 'start'])
  })

  it('ends only once what is on its way to the speaker has been heard', async () => {
    const context = Object.assign(fakeContext(), { outputLatency: 0.2, baseLatency: 0.05 })
    let ended = false
    createPlayer(() => context)
      .play(new ArrayBuffer(1))
      .then(() => (ended = true))
    await flush()
    context.sources[0].onended()
    await vi.advanceTimersByTimeAsync(249)
    expect([ended, context.events.includes('suspend')]).toEqual([false, false])
    await vi.advanceTimersByTimeAsync(1)
    expect([ended, context.events.at(-1)]).toEqual([true, 'suspend'])
  })

  it('is woken by a gesture without cutting a sound that follows', async () => {
    const context = fakeContext()
    const player = createPlayer(() => context)
    player.wake()
    player.play(new ArrayBuffer(1))
    await flush()
    expect(context.events).toEqual(['resume', 'resume', 'start'])
  })
})

describe('a sound that comes in pieces', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  function reading(pieces, decode = async (bytes) => ({ duration: 1, name: bytes.name })) {
    const context = fakeContext()
    context.decodeAudioData = (bytes) => {
      context.events.push(`decode ${bytes.name}`)
      return decode(bytes)
    }
    const player = createPlayer(() => context)
    const more = vi.fn(async () => pieces.shift() ?? null)
    const outcome = { done: false, failure: null }
    player.play({ name: 'one' }, more).then(
      () => (outcome.done = true),
      (err) => (outcome.failure = err)
    )
    const end = async () => {
      context.sources.at(-1).onended()
      await flush()
    }
    return { context, player, more, outcome, end }
  }

  const played = (context) => context.sources.map((source) => source.buffer.name)

  it('plays them in turn, decodes the next during the current one, and rests once at the end', async () => {
    const { context, more, outcome, end } = reading([{ name: 'two' }, { name: 'three' }])
    await flush()
    expect(more).toHaveBeenCalledTimes(1)
    expect(context.events).toEqual(['resume', 'decode one', 'start', 'decode two'])
    await end()
    expect(more).toHaveBeenCalledTimes(2)
    await end()
    expect(outcome.done).toBe(false)
    await end()
    expect(outcome.done).toBe(true)
    expect(played(context)).toEqual(['one', 'two', 'three'])
    expect(context.events.filter((event) => event === 'suspend')).toEqual(['suspend'])
    expect(context.events.at(-1)).toBe('suspend')
  })

  it('waits for a piece that is not there yet without resting, and can be cut meanwhile', async () => {
    const context = fakeContext()
    const player = createPlayer(() => context)
    let done = false
    player.play(new ArrayBuffer(1), () => new Promise(() => {})).then(() => (done = true))
    await flush()
    context.sources[0].onended()
    await flush()
    expect([done, context.events.includes('suspend')]).toEqual([false, false])
    player.stop()
    await flush()
    expect([done, context.events.at(-1)]).toEqual([true, 'suspend'])
  })

  it('asks and plays nothing more once stopped', async () => {
    const { context, player, more, outcome } = reading([{ name: 'two' }, { name: 'three' }])
    await flush()
    player.stop()
    await flush()
    expect(outcome.done).toBe(true)
    expect(more).toHaveBeenCalledTimes(1)
    expect(played(context)).toEqual(['one'])
  })

  it('lets the current sound finish before it fails for a piece that cannot be had', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const failing = { duration: 1 }
    const { context, outcome, end } = reading([{ name: 'two' }], async (bytes) => {
      if (bytes.name === 'two') {
        throw new Error('not a sound')
      }
      return failing
    })
    await flush()
    expect([outcome.done, outcome.failure]).toEqual([false, null])
    await end()
    expect(outcome.failure?.message).toBe('not a sound')
    expect(context.events.at(-1)).toBe('suspend')
    vi.restoreAllMocks()
  })
})
