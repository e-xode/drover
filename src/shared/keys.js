export const IMPORT_KEY = '+import'

export function newKeySelection(choice = '') {
  return { choice, path: '', filePassphrase: '', listed: false }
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
