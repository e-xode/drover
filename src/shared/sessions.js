function byIndex(a, b) {
  return a.index - b.index || a.tmuxName.localeCompare(b.tmuxName)
}

export function withKnownEngineTabs(listed, known) {
  const sessions = listed.map((session) => ({ ...session, tabs: [...session.tabs] }))
  const shown = new Set(sessions.flatMap((session) => session.tabs.map((tab) => tab.tmuxName)))
  known.forEach((session, position) => {
    const kept = session.tabs
      .filter((tab) => tab.engine && !shown.has(tab.tmuxName))
      .map((tab) => ({ ...tab, idleSeconds: Number.POSITIVE_INFINITY }))
    if (kept.length === 0) {
      return
    }
    const target = sessions.find((item) => item.name === session.name)
    if (target) {
      target.tabs = [...target.tabs, ...kept].sort(byIndex)
    } else {
      sessions.splice(position, 0, { ...session, tabs: kept })
    }
  })
  return sessions
}
