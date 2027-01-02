import { describe, expect, it, vi } from 'vitest'
import { checkKey, NO_INTERRUPTING, readInterrupting, readingWay, writeInterrupting } from '../../src/shared/interrupting'

function storageOf(entries = {}) {
  const kept = new Map(Object.entries(entries))
  return { getItem: (key) => kept.get(key) ?? null, setItem: (key, value) => kept.set(key, String(value)) }
}

const HEADSET = { kind: 'headset', cancels: false, name: 'Example headset' }
const SPEAKERS = { kind: 'speakers', cancels: true, name: 'Example speakers' }
const checked = (result, voice = 'device') => ({ on: true, checks: { [checkKey(voice, SPEAKERS)]: result } })

describe('what is kept about stopping a reading by voice', () => {
  it('is off and unchecked on a device that kept nothing', () => {
    expect(readInterrupting(storageOf())).toEqual({ on: false, checks: {} })
    expect(NO_INTERRUPTING).toEqual({ on: false, checks: {} })
  })

  it('keeps the choice and the checks in drover.interrupting, each by voice, kind and name', () => {
    const storage = storageOf()
    writeInterrupting(checked('passed'), storage)
    expect(storage.getItem('drover.interrupting')).toContain('device|speakers|Example speakers')
    expect(readInterrupting(storage)).toEqual(checked('passed'))
  })

  it.each([['not json'], ['null'], ['[]'], ['{"on":"yes","checks":{"a":"maybe","b":3}}']])('reads %s as off and unchecked', (kept) => {
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
    expect(readInterrupting(storageOf({ 'drover.interrupting': kept }))).toEqual({ on: false, checks: {} })
    logged.mockRestore()
  })
})

describe('whether a reading is watched', () => {
  it('is not while off, nor on an output that is not known', () => {
    expect(readingWay({ on: false, checks: {} }, 'device', HEADSET)).toBe('')
    expect(readingWay({ on: true, checks: {} }, 'device', { kind: 'unknown', cancels: true, name: '' })).toBe('')
  })

  it('is on a headset without a check', () => {
    expect(readingWay({ on: true, checks: {} }, 'server', HEADSET)).toBe('watch')
  })

  it('is on speakers only with a check passed for that voice and that output', () => {
    expect(readingWay(checked('passed'), 'device', SPEAKERS)).toBe('watch')
    expect(readingWay(checked('failed'), 'device', SPEAKERS)).toBe('unchecked')
    expect(readingWay(checked('passed'), 'server', SPEAKERS)).toBe('unchecked')
    expect(readingWay(checked('passed'), 'device', { ...SPEAKERS, name: 'Other speakers' })).toBe('unchecked')
    expect(readingWay(checked('passed'), 'device', { ...SPEAKERS, cancels: false })).toBe('unchecked')
  })
})
