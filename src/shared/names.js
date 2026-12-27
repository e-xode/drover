export const TAB_KINDS = ['claude', 'opencode', 'bash']

const SESSION_NAME = /^[a-z0-9][a-z0-9-]{0,31}$/

export function isValidSessionName(name) {
  return SESSION_NAME.test(name)
}

export function suggestSessionName(text) {
  return text
    .toLowerCase()
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 32)
}

export function tabLabel(tab, kindLabel) {
  return `${kindLabel} ${tab.index}`
}

export function selectionKey(machineId, session) {
  return `${machineId}/${session}`
}
