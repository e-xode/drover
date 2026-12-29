export const IMPORT_KEY = '+import'

export function newKeySelection(choice = '') {
  return { choice, path: '', filePassphrase: '', listed: false }
}

const OFFER_TITLES = { missing: 'key.offerTitle', unreadable: 'key.noneTitle' }
const SETUP_TITLES = { missing: 'key.createDrover', unreadable: 'key.createDrover', locked: 'key.unlockTitle' }
const STANDINGS = { ready: 'ready', locked: 'locked', missing: 'none', unreadable: 'none' }
const MACHINE_NEEDS = { key_missing: 'none', key_locked: 'locked' }

export function isKeychainSilent(keyError) {
  return keyError?.code === 'key_store'
}

export function keyStanding(key, keyError) {
  if (keyError) {
    return isKeychainSilent(keyError) ? 'silent' : 'failed'
  }
  return STANDINGS[key.state] || 'failed'
}

export function keySetupTitle(state, mode, { offer = false, keyError = null, key = null } = {}) {
  if (keyError) {
    return isKeychainSilent(keyError) ? 'key.keychainTitle' : 'key.dialogTitle'
  }
  if (mode === 'import') {
    return 'key.importTitle'
  }
  if (state === 'locked' && key && !key.needsPassphrase) {
    return 'key.lockedTitle'
  }
  if (offer && mode === 'form' && state === 'unreadable' && key?.deviceLock) {
    return 'key.erasedTitle'
  }
  return (offer && mode === 'form' && OFFER_TITLES[state]) || SETUP_TITLES[state] || 'key.dialogTitle'
}

export function machineKeyNeed(code, key, keyError, ownKey = '') {
  if (ownKey) {
    return code === 'key_locked' ? 'locked' : ''
  }
  if (code !== 'key_store') {
    return MACHINE_NEEDS[code] || ''
  }
  return keyStanding(key, keyError) === 'none' ? 'none' : 'silent'
}

export function needsDeviceKey(selection, keyState) {
  return !selection.choice && keyState !== 'ready'
}

export function isKeySelectionComplete({ choice, path, missing }) {
  if (missing) {
    return false
  }
  return choice !== IMPORT_KEY || path.trim() !== ''
}

export function isLastUseOfKey(machines, machine) {
  return Boolean(machine.key) && !machines.some((other) => other.id !== machine.id && other.key === machine.key)
}

export function everyMachineHasItsKey(machines) {
  const remote = machines.filter((machine) => !machine.local)
  return remote.length > 0 && remote.every((machine) => Boolean(machine.key))
}

export function keySource({ choice, path, filePassphrase }) {
  return choice === IMPORT_KEY ? { key: '', file: { path, filePassphrase: filePassphrase || null } } : { key: choice, file: null }
}
