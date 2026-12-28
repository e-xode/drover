export const IMPORT_KEY = '+import'

export function newKeySelection(choice = '') {
  return { choice, path: '', filePassphrase: '', listed: false }
}

const SETUP_TITLES = { missing: 'key.createTitle', locked: 'key.unlockTitle', unreadable: 'key.unreadableTitle' }

export function keySetupTitle(state, mode) {
  return mode === 'import' ? 'key.importTitle' : SETUP_TITLES[state] || 'key.dialogTitle'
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

export function keySource({ choice, path, filePassphrase }) {
  return choice === IMPORT_KEY ? { key: '', file: { path, filePassphrase: filePassphrase || null } } : { key: choice, file: null }
}
