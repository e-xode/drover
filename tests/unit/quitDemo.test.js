import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

async function demonstration(voice) {
  vi.resetModules()
  const done = []
  const kept = new Map([['drover.demo', '{"language":"fr"}']])
  vi.stubGlobal('sessionStorage', { getItem: (key) => kept.get(key) ?? null, removeItem: (key) => kept.delete(key) })
  vi.stubGlobal('location', { reload: () => done.push('reload') })
  const { quitDemo } = await import('../../src/shared/demo')
  const backend = {
    voiceGet: async () => ({ transcriber: 'device' }),
    dictationCancel: async () => done.push('cancel'),
    ...voice(done)
  }
  return { done, kept, quit: () => quitDemo(backend) }
}

describe('leaving the demonstration', () => {
  let logged

  beforeEach(() => {
    vi.useFakeTimers()
    logged = vi.spyOn(console, 'error').mockImplementation(() => {})
  })

  afterEach(() => {
    vi.useRealTimers()
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  })

  it('cancels a recording before it reloads', async () => {
    const { done, kept, quit } = await demonstration((done) => ({
      dictationCancel: () => Promise.resolve().then(() => done.push('cancel'))
    }))
    await quit()
    expect(done).toEqual(['cancel', 'reload'])
    expect(kept.size).toBe(0)
  })

  it('leaves though the recording cannot be cancelled', async () => {
    const { done, quit } = await demonstration(() => ({ dictationCancel: () => Promise.reject(new Error('refused')) }))
    await quit()
    expect(done).toEqual(['reload'])
    expect(logged).toHaveBeenCalledTimes(1)
  })

  it('waits a second at most for a phone that does not answer', async () => {
    const { done, quit } = await demonstration(() => ({ dictationCancel: () => new Promise(() => {}) }))
    const left = quit()
    await vi.advanceTimersByTimeAsync(999)
    expect(done).toEqual([])
    await vi.advanceTimersByTimeAsync(1)
    await left
    expect(done).toEqual(['reload'])
  })

  it('asks nothing of a device without dictation', async () => {
    const { done, quit } = await demonstration(() => ({ voiceGet: async () => ({ transcriber: 'off' }) }))
    await quit()
    expect(done).toEqual(['reload'])
  })
})
