import { selectionKey } from './names'
import { seenKey } from './seen'

export const URGENCY = ['waiting', 'failed', 'done', 'working']
const LISTED = ['ok', 'busy']
const WAITING_KINDS = ['permission', 'question', 'auth']

export function mostUrgent(names) {
  return URGENCY.find((name) => names.includes(name)) || null
}

export function tabState(fleet, machineId, tab) {
  const name = tab.state?.name
  if (!LISTED.includes(fleet.status[machineId]?.state) || !URGENCY.includes(name)) {
    return null
  }
  return name === 'done' && fleet.seen[seenKey(machineId, tab.tmuxName)] === tab.state.since ? null : name
}

export function stateLabelKey(tab, name) {
  return name === 'waiting' && WAITING_KINDS.includes(tab.state?.kind) ? `states.waitingFor.${tab.state.kind}` : `states.${name}`
}

export function sessionState(fleet, machineId, session) {
  return mostUrgent(session.tabs.map((tab) => tabState(fleet, machineId, tab)))
}

export function machineState(fleet, machineId) {
  return mostUrgent((fleet.sessions[machineId] || []).map((session) => sessionState(fleet, machineId, session)))
}

export function waitingCount(fleet) {
  return fleet.machines.flatMap((machine) => (fleet.sessions[machine.id] || []).filter((session) => sessionState(fleet, machine.id, session) === 'waiting')).length
}

function isShown(fleet, { machineId, session, tmuxName }) {
  return fleet.selection?.machineId === machineId && fleet.selection.session === session && fleet.activeTab[selectionKey(machineId, session)] === tmuxName
}

export function nextWaiting(fleet) {
  const tabs = fleet.machines.flatMap((machine) =>
    (fleet.sessions[machine.id] || []).flatMap((session) =>
      session.tabs.map((tab) => ({ machineId: machine.id, session: session.name, tmuxName: tab.tmuxName, waiting: tabState(fleet, machine.id, tab) === 'waiting' }))
    )
  )
  const shown = tabs.findIndex((tab) => isShown(fleet, tab))
  const found = [...tabs.slice(shown + 1), ...tabs.slice(0, shown + 1)].find((tab) => tab.waiting)
  return found ? { machineId: found.machineId, session: found.session, tmuxName: found.tmuxName } : null
}
