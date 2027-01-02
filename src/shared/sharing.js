import { inOrder } from './order'
import { defaultStorage } from './storage'

const KEY = 'drover.shareDismissed'
const UNREAD = ['idle', 'loading']

export function readShareDismissed(storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return false
  }
  try {
    return store.getItem(KEY) === 'true'
  } catch (err) {
    console.error(err)
    return false
  }
}

export function writeShareDismissed(storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return
  }
  try {
    store.setItem(KEY, 'true')
  } catch (err) {
    console.error(err)
  }
}

export function asksToShare(fleet) {
  const reachesAnother = fleet.machines.some((machine) => !machine.local && !fleet.status[machine.id]?.unshared)
  if (!fleet.shareOffered || fleet.shareDismissed || !reachesAnother) {
    return false
  }
  return fleet.machines.every((machine) => !UNREAD.includes(fleet.status[machine.id]?.state ?? 'idle'))
}

export function addressOf(machine) {
  const host = machine.host.includes(':') ? `[${machine.host}]` : machine.host
  return `${machine.user}@${host}:${machine.port}`
}

export function sharedOnto(shown, listed) {
  const labels = new Map(listed.map((machine) => [machine.id, machine.label]))
  const renamed = shown.map((machine) => (labels.has(machine.id) ? { ...machine, label: labels.get(machine.id) } : machine))
  return inOrder(
    renamed,
    listed.map((machine) => machine.id),
    'id'
  )
}
