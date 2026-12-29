import { effectScope, nextTick, reactive, ref } from 'vue'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { guardedFromNow, SWAP_GUARD_MS } from '../../src/shared/tapGuard'
import { useLingering } from '../../src/shared/useLingering'

const scopes = []

function setup() {
  const tab = reactive({ id: 'tab-1', state: 'working' })
  const finger = ref(false)
  const scope = effectScope()
  scopes.push(scope)
  const lingering = scope.run(() => useLingering({ key: () => tab.id, state: () => tab.state, finger, snapshot: (was) => ({ stop: was === 'working' }) }))
  const becomes = async (values) => {
    Object.assign(tab, values)
    await nextTick()
  }
  const touch = async (down) => {
    finger.value = down
    await nextTick()
  }
  return { lingering, becomes, touch }
}

describe('the mic when its tab starts to wait', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => {
    scopes.splice(0).forEach((scope) => scope.stop())
    vi.useRealTimers()
  })

  it('stays for the guard time, then goes', async () => {
    const { lingering, becomes } = setup()
    await becomes({ state: 'waiting' })
    expect(lingering.value).toEqual({ stop: true })
    vi.advanceTimersByTime(SWAP_GUARD_MS - 1)
    expect(lingering.value).not.toBeNull()
    vi.advanceTimersByTime(1)
    expect(lingering.value).toBeNull()
  })

  it('stays while the finger is down, and the guard time starts when it is up', async () => {
    const { lingering, becomes, touch } = setup()
    await touch(true)
    await becomes({ state: 'waiting' })
    vi.advanceTimersByTime(SWAP_GUARD_MS * 4)
    expect(lingering.value).not.toBeNull()
    await touch(false)
    vi.advanceTimersByTime(SWAP_GUARD_MS - 1)
    expect(lingering.value).not.toBeNull()
    vi.advanceTimersByTime(1)
    expect(lingering.value).toBeNull()
    await touch(true)
    expect(lingering.value).toBeNull()
  })

  it('does not stay for another tab, nor once the tab stops waiting', async () => {
    const { lingering, becomes } = setup()
    await becomes({ id: 'tab-2', state: 'waiting' })
    expect(lingering.value).toBeNull()
    await becomes({ state: null })
    await becomes({ state: 'waiting' })
    expect(lingering.value).toEqual({ stop: false })
    await becomes({ state: 'working' })
    expect(lingering.value).toBeNull()
  })
})

describe('a button that appears under a tap', () => {
  it('ignores what is tapped before the guard time', () => {
    let now = 1000
    const act = vi.fn()
    const guarded = guardedFromNow(act, () => now)
    guarded('a')
    now += SWAP_GUARD_MS - 1
    guarded('a')
    expect(act).not.toHaveBeenCalled()
    now += 1
    guarded('b')
    expect(act).toHaveBeenCalledExactlyOnceWith('b')
  })
})
