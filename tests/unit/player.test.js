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
