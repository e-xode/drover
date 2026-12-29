import { isHidden } from './hidden'
import { isQuiet } from './quiet'
import { mostUrgent, tabState } from './states'
import { defaultStorage } from './storage'

const KEY = 'drover.notices'
const LONG_MS = 8000
const SHORT_MS = 5000

export const NOTICE_STATES = ['waiting', 'failed', 'done']
export const DEFAULT_NOTICES = Object.freeze({ shown: true, states: NOTICE_STATES })

export function readNoticeSettings(storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return DEFAULT_NOTICES
  }
  try {
    const kept = JSON.parse(store.getItem(KEY) ?? '{}')
    return {
      shown: kept?.shown !== false,
      states: Array.isArray(kept?.states) ? NOTICE_STATES.filter((name) => kept.states.includes(name)) : NOTICE_STATES
    }
  } catch (err) {
    console.error(err)
    return DEFAULT_NOTICES
  }
}

export function writeNoticeSettings(settings, storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return
  }
  try {
    store.setItem(KEY, JSON.stringify(settings))
  } catch (err) {
    console.error(err)
  }
}

function stampOf(tab) {
  return tab.state ? `${tab.state.name}@${tab.state.since}` : ''
}

export function tabStamps(sessions) {
  return new Map(sessions.flatMap((session) => session.tabs.map((tab) => [tab.tmuxName, stampOf(tab)])))
}

export function arrivals(before, machineId, sessions) {
  if (!before) {
    return []
  }
  return sessions.flatMap((session) =>
    session.tabs
      .filter((tab) => NOTICE_STATES.includes(tab.state?.name) && before.has(tab.tmuxName) && before.get(tab.tmuxName) !== stampOf(tab))
      .map((tab) => ({ machineId, session: session.name, tmuxName: tab.tmuxName, name: tab.state.name, since: tab.state.since }))
  )
}

export function isSameTab(one, other) {
  return one.machineId === other.machineId && one.tmuxName === other.tmuxName
}

function isOnScreen(fleet, { machineId, session }) {
  return fleet.selection?.machineId === machineId && fleet.selection.session === session
}

function stands(fleet, item) {
  const { machineId, session, tmuxName, name, since } = item
  if (!fleet.noticeSettings.states.includes(name) || isQuiet(fleet, machineId) || isHidden(fleet, machineId, session) || isOnScreen(fleet, item)) {
    return false
  }
  const listed = (fleet.sessions[machineId] || []).find((found) => found.name === session)
  const tab = listed?.tabs.find((found) => found.tmuxName === tmuxName)
  return Boolean(tab) && tab.state?.since === since && tabState(fleet, machineId, tab) === name
}

export function standing(fleet, items = fleet.notices) {
  return fleet.noticeSettings.shown ? items.filter((item) => stands(fleet, item)) : []
}

function bySession(items) {
  const sessions = new Map()
  for (const item of items) {
    const key = `${item.machineId}/${item.session}`
    const known = sessions.get(key)
    if (!known || mostUrgent([known.name, item.name]) !== known.name) {
      sessions.set(key, item)
    }
  }
  return [...sessions.values()]
}

export function currentNotice(fleet) {
  const sessions = bySession(standing(fleet))
  if (sessions.length === 0) {
    return null
  }
  const state = mostUrgent(sessions.map((item) => item.name))
  const groups = ['failed', 'waiting', 'done'].map((name) => ({ name, items: sessions.filter((item) => item.name === name) })).filter(({ items }) => items.length > 0)
  const ordered = groups.flatMap(({ items }) => items)
  const [target] = ordered
  const session = fleet.sessions[target.machineId].find((item) => item.name === target.session)
  return {
    state,
    target,
    label: session.label,
    kind: session.tabs.find((tab) => tab.tmuxName === target.tmuxName).state.kind,
    count: sessions.length,
    counts: groups.map(({ name, items }) => ({ name, count: items.length })),
    machines: [...new Set(ordered.map((item) => item.machineId))].map((id) => fleet.machines.find((machine) => machine.id === id)?.label).filter(Boolean)
  }
}

export function noticeDuration(items) {
  return items.some((item) => item.name !== 'done') ? LONG_MS : SHORT_MS
}
