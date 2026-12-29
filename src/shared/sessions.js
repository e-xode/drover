import { inOrder } from './order'

const LISTS_EVERY_ENGINE_TAB = ['engine_required', 'engine_unusable']

export function listsEngineTabs(refusal) {
  return !refusal || LISTS_EVERY_ENGINE_TAB.includes(refusal.code)
}

export function byCreation(tabs) {
  return [...tabs].sort((a, b) => a.index - b.index || a.tmuxName.localeCompare(b.tmuxName))
}

export function withKnownEngineTabs(listed, known) {
  const sessions = listed.map((session) => ({ ...session, tabs: [...session.tabs] }))
  const shown = new Set(sessions.flatMap((session) => session.tabs.map((tab) => tab.tmuxName)))
  known.forEach((session, position) => {
    const kept = session.tabs
      .filter((tab) => tab.engine && !shown.has(tab.tmuxName))
      .map((tab) => ({ ...tab, state: null }))
    if (kept.length === 0) {
      return
    }
    const target = sessions.find((item) => item.name === session.name)
    if (target) {
      const before = session.tabs.map((tab) => tab.tmuxName)
      target.tabs = inOrder([...target.tabs, ...kept], before, 'tmuxName')
    } else {
      sessions.splice(position, 0, { ...session, tabs: kept })
    }
  })
  return sessions
}
