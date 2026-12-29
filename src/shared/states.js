import { isHidden } from './hidden'
import { seenKey } from './seen'

export const URGENCY = ['failed', 'waiting', 'working', 'failedSeen', 'done', 'seen']
const REPORTED = ['working', 'waiting', 'done', 'failed']
const ONCE_SEEN = { done: 'seen', failed: 'failedSeen' }
const SHAPES = { seen: 'done', failedSeen: 'failed' }
const NEEDS_HIM = ['failed', 'waiting']
const FINISHED = ['done', 'seen']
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

export function isFinished(name) {
  return FINISHED.includes(name)
}

export function finishedTabs(fleet, machineId, tabs) {
  return tabs.filter((tab) => isFinished(tabState(fleet, machineId, tab))).map((tab) => `${tab.tmuxName}@${tab.state.since}`)
}

export function arrivesDone(name, finished, known) {
  return isFinished(name) && finished.some((tab) => !known.includes(tab))
}

export function stateShape(name) {
  return SHAPES[name] || name
}

function isShown(fleet, machineId, session) {
  return fleet.selection?.machineId === machineId && fleet.selection.session === session.name
}

function isPeeked(fleet, machineId) {
  return fleet.peeked.includes(machineId)
}

function asideState(fleet, machineId, session) {
  const name = sessionState(fleet, machineId, session)
  return NEEDS_HIM.includes(name) ? name : null
}

function reportedState(fleet, machineId, session) {
  return isHidden(fleet, machineId, session.name) ? asideState(fleet, machineId, session) : sessionState(fleet, machineId, session)
}

function rowState(fleet, machineId, session) {
  return isPeeked(fleet, machineId) ? sessionState(fleet, machineId, session) : reportedState(fleet, machineId, session)
}

export function movingStates(fleet, noticed = null) {
  const shown = new Set([noticed])
  for (const machine of fleet.machines) {
    const sessions = fleet.sessions[machine.id] || []
    sessions.filter((session) => isShown(fleet, machine.id, session)).forEach((session) => session.tabs.forEach((tab) => shown.add(tabState(fleet, machine.id, tab))))
    const visible = fleet.collapsed.includes(machine.id) ? [machineState(fleet, machine.id)] : sessions.map((session) => rowState(fleet, machine.id, session))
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
  return mostUrgent((fleet.sessions[machineId] || []).map((session) => reportedState(fleet, machineId, session)))
}

export function asideMark(fleet, machineId) {
  return mostUrgent((fleet.sessions[machineId] || []).filter((session) => isHidden(fleet, machineId, session.name)).map((session) => asideState(fleet, machineId, session)))
}

export function waitingCount(fleet) {
  return fleet.machines.flatMap((machine) => (fleet.sessions[machine.id] || []).filter((session) => session.tabs.some((tab) => tabState(fleet, machine.id, tab) === 'waiting'))).length
}

export function sessionFinished(fleet, machineId, session) {
  return finishedTabs(fleet, machineId, session.tabs)
}

export function machineFinished(fleet, machineId) {
  return (fleet.sessions[machineId] || []).filter((session) => !isHidden(fleet, machineId, session.name)).flatMap((session) => sessionFinished(fleet, machineId, session))
}
