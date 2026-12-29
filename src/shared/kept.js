export const KEPT_SESSIONS = 5
export const MACHINE_TERMINALS = 8

function sameSession(one, other) {
  return Boolean(one && other) && one.machineId === other.machineId && one.session === other.session
}

export function shownFirst(recent, shown) {
  return shown ? [shown, ...recent.filter((item) => !sameSession(item, shown))] : recent
}

export function openTabs(tabs, activeTab, { settled = true, terminals = MACHINE_TERMINALS } = {}) {
  if (!settled) {
    return tabs.filter((tab) => tab.tmuxName === activeTab)
  }
  if (tabs.length <= terminals) {
    return tabs
  }
  const shows = tabs.some((tab) => tab.tmuxName === activeTab)
  const others = tabs.filter((tab) => tab.tmuxName !== activeTab).slice(0, shows ? terminals - 1 : terminals)
  return tabs.filter((tab) => tab.tmuxName === activeTab || others.includes(tab))
}

export function keptSessions({ shown, recent, find, keeps, aside = () => false, sessions = KEPT_SESSIONS, terminals = MACHINE_TERMINALS }) {
  const kept = []
  const used = {}
  const full = new Set()
  for (const item of shownFirst(recent, shown)) {
    if (kept.length >= sessions) {
      break
    }
    const visible = sameSession(item, shown)
    const found = find(item)
    if (!found || (!visible && (aside(item) || !keeps(item.machineId)))) {
      continue
    }
    const total = (used[item.machineId] || 0) + Math.min(found.session.tabs.length, terminals)
    if (!visible && (full.has(item.machineId) || total > terminals)) {
      full.add(item.machineId)
      continue
    }
    used[item.machineId] = total
    kept.push({ ...found, machineId: item.machineId, name: item.session, visible })
  }
  return kept
}
