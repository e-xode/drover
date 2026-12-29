import { describe, expect, it } from 'vitest'
import { everyMachineHasItsKey, isKeySelectionComplete, isLastUseOfKey, keySetupTitle, keyStanding, machineKeyNeed, needsDeviceKey } from '../../src/shared/keys'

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
    expect(keySetupTitle('missing', 'form')).toBe('key.createDrover')
    expect(keySetupTitle('locked', 'form')).toBe('key.unlockTitle')
    expect(keySetupTitle('unreadable', 'form')).toBe('key.createDrover')
    expect(keySetupTitle('unreadable', 'import')).toBe('key.importTitle')
    expect(keySetupTitle('ready', 'form')).toBe('key.dialogTitle')
  })

  it('titles the start-up screen by what is true, and never calls a leftover entry a key', () => {
    const offer = { offer: true }
    expect(keySetupTitle('missing', 'form', offer)).toBe('key.offerTitle')
    expect(keySetupTitle('unreadable', 'form', offer)).toBe('key.noneTitle')
    expect(keySetupTitle('unreadable', 'create', offer)).toBe('key.createDrover')
    expect(keySetupTitle('locked', 'form', offer)).toBe('key.unlockTitle')
    expect(keySetupTitle('missing', 'form', { offer: true, keyError: { code: 'key_store' } })).toBe('key.keychainTitle')
    expect(keySetupTitle('missing', 'form', { keyError: { code: 'io' } })).toBe('key.dialogTitle')
  })

  it('titles the keys of a phone by its screen lock', () => {
    const underLock = { needsPassphrase: false, deviceLock: true }
    expect(keySetupTitle('locked', 'form', { offer: true, key: underLock })).toBe('key.lockedTitle')
    expect(keySetupTitle('locked', 'form', { key: underLock })).toBe('key.lockedTitle')
    expect(keySetupTitle('locked', 'form', { offer: true, key: { needsPassphrase: true, deviceLock: false } })).toBe('key.unlockTitle')
    expect(keySetupTitle('unreadable', 'form', { offer: true, key: underLock })).toBe('key.erasedTitle')
    expect(keySetupTitle('unreadable', 'form', { offer: true, key: { needsPassphrase: false, deviceLock: false } })).toBe('key.noneTitle')
    expect(keySetupTitle('unreadable', 'form', { key: underLock })).toBe('key.createDrover')
    expect(keySetupTitle('missing', 'form', { offer: true, key: underLock })).toBe('key.offerTitle')
  })

  it('offers a creation only when no key exists and the storage answered', () => {
    expect(keyStanding({ state: 'missing' }, null)).toBe('none')
    expect(keyStanding({ state: 'unreadable' }, null)).toBe('none')
    expect(keyStanding({ state: 'locked' }, null)).toBe('locked')
    expect(keyStanding({ state: 'ready' }, null)).toBe('ready')
    expect(keyStanding({ state: 'missing' }, { code: 'key_store' })).toBe('silent')
    expect(keyStanding({ state: 'unreadable' }, { code: 'io' })).toBe('failed')
  })

  it('tells a machine set to a key that does not exist from one whose key cannot be asked for', () => {
    expect(machineKeyNeed('key_missing', { state: 'missing' }, null)).toBe('none')
    expect(machineKeyNeed('key_store', { state: 'unreadable' }, null)).toBe('none')
    expect(machineKeyNeed('key_store', { state: 'ready' }, null)).toBe('silent')
    expect(machineKeyNeed('key_store', { state: 'unreadable' }, { code: 'key_store' })).toBe('silent')
    expect(machineKeyNeed('key_locked', { state: 'locked' }, null)).toBe('locked')
    expect(machineKeyNeed('auth_failed', { state: 'missing' }, null)).toBe('')
  })

  it('never says of a machine with its own key that it is set to the key of Drover', () => {
    expect(machineKeyNeed('key_store', { state: 'unreadable' }, null, 'id_work')).toBe('')
    expect(machineKeyNeed('key_store', { state: 'missing' }, null, 'id_work')).toBe('')
    expect(machineKeyNeed('key_store', { state: 'ready' }, { code: 'key_store' }, 'id_work')).toBe('')
    expect(machineKeyNeed('key_missing', { state: 'missing' }, null, 'id_work')).toBe('')
    expect(machineKeyNeed('key_store', { state: 'unreadable' }, null, '')).toBe('none')
  })

  it('offers to unlock when the key of a machine itself is closed', () => {
    expect(machineKeyNeed('key_locked', { state: 'locked' }, null, 'id_work')).toBe('locked')
  })

  it('says that machines use their own keys only when every remote one does', () => {
    expect(everyMachineHasItsKey([{ key: 'work' }, { local: true }])).toBe(true)
    expect(everyMachineHasItsKey([{ key: 'work' }, { key: '' }])).toBe(false)
    expect(everyMachineHasItsKey([{ local: true }])).toBe(false)
  })

  it('holds back a machine that would use the key of the device, not one with a key of its own', () => {
    expect(needsDeviceKey({ choice: '' }, 'missing')).toBe(true)
    expect(needsDeviceKey({ choice: '' }, 'unreadable')).toBe(true)
    expect(needsDeviceKey({ choice: '' }, 'ready')).toBe(false)
    expect(needsDeviceKey({ choice: 'id_work' }, 'missing')).toBe(false)
    expect(needsDeviceKey({ choice: '+import' }, 'locked')).toBe(false)
  })
})
