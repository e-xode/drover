import { reactive } from 'vue'

const KEY = 'drover.keys'
const SHELL_KIND = 'bash'

export function tabGroup(kind) {
  return kind === SHELL_KIND ? 'shell' : 'agent'
}

export function readOpenRows(storage) {
  const store = storage ?? globalThis.localStorage
  if (!store) {
    return {}
  }
  try {
    const kept = JSON.parse(store.getItem(KEY) ?? '{}')
    return { agent: kept?.agent === true, shell: kept?.shell === true }
  } catch (err) {
    console.error(err)
    return {}
  }
}

export function writeOpenRows(rows, storage) {
  try {
    ;(storage ?? globalThis.localStorage).setItem(KEY, JSON.stringify(rows))
  } catch (err) {
    console.error(err)
  }
}

const open = reactive(readOpenRows())

export function rowOpen(kind) {
  return Boolean(open[tabGroup(kind)])
}

export function toggleRow(kind, storage) {
  const group = tabGroup(kind)
  open[group] = !open[group]
  writeOpenRows(open, storage)
  return open[group]
}
