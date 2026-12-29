import { afterEach, describe, expect, it, vi } from 'vitest'

async function failedWith(flag) {
  vi.resetModules()
  const kept = new Map(flag ? [['drover.demo', flag]] : [])
  const reload = vi.fn()
  vi.stubGlobal('sessionStorage', { getItem: (key) => kept.get(key) ?? null, removeItem: (key) => kept.delete(key) })
  vi.stubGlobal('location', { reload })
  const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
  const { abandonDemo } = await import('../../src/shared/demo')
  abandonDemo(new Error('no demonstration'))
  return { kept, reload, logged }
}

describe('a start that fails', () => {
  afterEach(() => {
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  })

  it('leaves the demonstration and starts the application again', async () => {
    const { kept, reload, logged } = await failedWith('{"language":"fr"}')
    expect(logged).toHaveBeenCalledTimes(1)
    expect(kept.size).toBe(0)
    expect(reload).toHaveBeenCalledTimes(1)
  })

  it('is only reported outside the demonstration', async () => {
    const { reload, logged } = await failedWith(null)
    expect(logged).toHaveBeenCalledTimes(1)
    expect(reload).not.toHaveBeenCalled()
  })
})
