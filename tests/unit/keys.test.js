import { describe, expect, it } from 'vitest'
import { isKeySelectionComplete, isLastUseOfKey, keySetupTitle, needsDeviceKey } from '../../src/shared/keys'

const machine = (id, key) => ({ id, key })

describe('isLastUseOfKey', () => {
  it('is true only when the machine has a key of its own that no other machine uses', () => {
    const alone = machine('a', 'work')
    expect(isLastUseOfKey([alone, machine('b', 'other')], alone)).toBe(true)
    expect(isLastUseOfKey([alone, machine('b', 'work')], alone)).toBe(false)
    expect(isLastUseOfKey([machine('c', '')], machine('c', ''))).toBe(false)
  })
})

describe('a key named by the configuration but absent here', () => {
  it('waits for an explicit choice', () => {
    expect(isKeySelectionComplete({ choice: 'id_work', path: '', missing: true })).toBe(false)
    expect(isKeySelectionComplete({ choice: 'id_work', path: '' })).toBe(true)
  })
})

describe('a device without a usable key', () => {
  it('titles each step of setting the key up', () => {
    expect(keySetupTitle('missing', 'form')).toBe('key.createTitle')
    expect(keySetupTitle('locked', 'form')).toBe('key.unlockTitle')
    expect(keySetupTitle('unreadable', 'replace')).toBe('key.unreadableTitle')
    expect(keySetupTitle('unreadable', 'import')).toBe('key.importTitle')
    expect(keySetupTitle('ready', 'form')).toBe('key.dialogTitle')
  })

  it('holds back a machine that would use the key of the device, not one with a key of its own', () => {
    expect(needsDeviceKey({ choice: '' }, 'missing')).toBe(true)
    expect(needsDeviceKey({ choice: '' }, 'unreadable')).toBe(true)
    expect(needsDeviceKey({ choice: '' }, 'ready')).toBe(false)
    expect(needsDeviceKey({ choice: 'id_work' }, 'missing')).toBe(false)
    expect(needsDeviceKey({ choice: '+import' }, 'locked')).toBe(false)
  })
})
