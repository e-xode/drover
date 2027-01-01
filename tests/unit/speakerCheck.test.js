import { afterEach, describe, expect, it, vi } from 'vitest'
import { checkFailureKey, checkSpeakers } from '../../src/shared/speakerCheck'

const refusal = (code) => Object.assign(new Error(code), { code })
const settled = () => new Promise((resolve) => setTimeout(resolve))

function setup({ opens = true, refused = '', same = true } = {}) {
  const log = []
  const line = {}
  const sound = {}
  const listen = (events, options) => {
    log.push(['watch', options])
    line.events = events
    if (refused) {
      return Promise.reject(refusal(refused))
    }
    return new Promise((resolve, reject) => {
      Object.assign(line, { resolve, reject })
      if (opens) {
        events.ready()
      }
    })
  }
  const halt = async (over) => {
    log.push(['halt', over])
    line.resolve?.('stopped')
  }
  const sample = {
    play: () =>
      new Promise((resolve, reject) => {
        log.push(['play'])
        Object.assign(sound, { resolve, reject })
      }),
    stop: async () => {
      log.push(['voice stopped'])
      sound.resolve?.()
    }
  }
  const check = checkSpeakers({ listen, halt, sample, unchanged: async () => same })
  return { check, log, line, sound }
}

const named = (log) => log.map(([name]) => name)

describe('the check of the speakers', () => {
  afterEach(() => vi.restoreAllMocks())

  it('passes when the whole sentence is read without a voice heard, then closes the microphone', async () => {
    const world = setup()
    const result = world.check.run()
    await settled()
    expect(world.log).toEqual([['watch', { watch: 'check' }], ['play']])
    world.sound.resolve()
    expect(await result).toBe('passed')
    expect(world.log.at(-1)).toEqual(['halt', false])
  })

  it('fails and stops the voice when its own voice is heard', async () => {
    const world = setup()
    const result = world.check.run()
    await settled()
    world.line.events.interrupted()
    world.line.resolve('stopped')
    expect(await result).toBe('failed')
    expect(named(world.log)).toContain('voice stopped')
  })

  it.each([
    ['microphone_unavailable', 'errors.microphone_unavailable'],
    ['dictation_denied', 'errors.microphone_denied'],
    ['dictation_unavailable', 'errors.dictation_unavailable']
  ])('records nothing and says why when the watch is refused with %s', async (code, key) => {
    const world = setup({ refused: code })
    const refused = await world.check.run().catch((err) => err)
    expect(refused).toMatchObject({ code })
    expect(checkFailureKey(refused)).toBe(key)
    expect(named(world.log)).not.toContain('play')
  })

  it('leaves a failure of the voice to be told as one', () => {
    expect(checkFailureKey(refusal('voice_failed'))).toBe('')
  })

  it('records nothing when the output changed and the watch ended by itself', async () => {
    const world = setup()
    const result = world.check.run()
    await settled()
    world.line.resolve('stopped')
    await settled()
    world.sound.resolve()
    expect(await result).toBe('')
  })

  it('records nothing when another output is there at the end', async () => {
    const world = setup({ same: false })
    const result = world.check.run()
    await settled()
    world.sound.resolve()
    expect(await result).toBe('')
  })

  it('records nothing when it is stopped by hand', async () => {
    const world = setup()
    const result = world.check.run()
    await settled()
    world.check.cancel()
    expect(await result).toBe('')
    expect(named(world.log)).toEqual(['watch', 'play', 'halt', 'voice stopped'])
  })

  it('records nothing and reads nothing when it is stopped before the microphone opened', async () => {
    const world = setup({ opens: false })
    const result = world.check.run()
    await settled()
    world.check.cancel()
    expect(await result).toBe('')
    expect(named(world.log)).not.toContain('play')
  })

  it('touches no microphone once it is over, whoever stops it then', async () => {
    const world = setup()
    const result = world.check.run()
    await settled()
    world.sound.resolve()
    await result
    const made = world.log.length
    world.check.cancel()
    await settled()
    expect(world.log).toHaveLength(made)
  })

  it('records nothing when the voice could not speak', async () => {
    const world = setup()
    const result = world.check.run()
    await settled()
    world.sound.reject(refusal('voice_failed'))
    await expect(result).rejects.toMatchObject({ code: 'voice_failed' })
    expect(world.log.at(-1)).toEqual(['halt', false])
  })
})
