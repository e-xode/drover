export const IMPORT_KEY = '+import'

export function newKeySelection(choice = '') {
  return { choice, path: '', filePassphrase: '' }
}

export function isKeySelectionComplete({ choice, path }) {
  return choice !== IMPORT_KEY || path.trim() !== ''
}
