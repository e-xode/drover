import { ref } from 'vue'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { until } from '../../src/shared/until'

beforeEach(() => vi.useFakeTimers())
afterEach(() => vi.useRealTimers())

describe('a wait for something to become true', () => {
  it('ends at once when it already is', async () => {
    expect(await until(() => 'there', 10)).toBe('there')
  })

  it('ends as soon as it is', async () => {
    const flag = ref(false)
    const waited = until(() => flag.value, 1000)
    flag.value = true
    expect(await waited).toBe(true)
    expect(vi.getTimerCount()).toBe(0)
  })

  it('gives up after its time', async () => {
    const waited = until(() => false, 1000)
    await vi.advanceTimersByTimeAsync(1000)
    expect(await waited).toBe(false)
  })
})
