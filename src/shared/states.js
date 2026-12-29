import { seenKey } from './seen'

export const URGENCY = ['failed', 'waiting', 'working', 'failedSeen', 'done', 'seen']
const REPORTED = ['working', 'waiting', 'done', 'failed']
const ONCE_SEEN = { done: 'seen', failed: 'failedSeen' }
const SHAPES = { seen: 'done', failedSeen: 'failed' }
const MOVING = ['working', 'waiting', 'failed']
const LISTED = ['ok', 'busy']
const WAITING_KINDS = ['permission', 'question', 'auth']

export function mostUrgent(names) {
  return URGENCY.find((name) => names.includes(name)) || null
}

export function tabState(fleet, machineId, tab) {
  const name = tab.state?.name
  if (!LISTED.includes(fleet.status[machineId]?.state) || !REPORTED.includes(name)) {
    return null
  }
  const seen = name in ONCE_SEEN && fleet.seen[seenKey(machineId, tab.tmuxName)] === tab.state.since
  return seen ? ONCE_SEEN[name] : name
}

export function arrivesDone(name, before) {
  return name === 'done' && Boolean(before) && before !== 'done'
}

export function stateShape(name) {
  return SHAPES[name] || name
}

export function movingStates(fleet) {
  const shown = new Set()
  for (const machine of fleet.machines) {
    const marks = []
    for (const session of fleet.sessions[machine.id] || []) {
      const names = session.tabs.map((tab) => tabState(fleet, machine.id, tab))
      marks.push(mostUrgent(names))
      if (fleet.selection?.machineId === machine.id && fleet.selection.session === session.name) {
        names.forEach((name) => shown.add(name))
      }
    }
    const visible = fleet.collapsed.includes(machine.id) ? [mostUrgent(marks)] : marks
    visible.forEach((name) => shown.add(name))
  }
  return MOVING.filter((name) => shown.has(name))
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
  return fleet.machines.flatMap((machine) => (fleet.sessions[machine.id] || []).filter((session) => session.tabs.some((tab) => tabState(fleet, machine.id, tab) === 'waiting'))).length
}
