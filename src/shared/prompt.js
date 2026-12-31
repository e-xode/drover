import { reactive } from 'vue'
import { listsEngineTabs } from './sessions'

const drafts = reactive(new Map())
const agents = reactive(new Map())

export function draftId(machineId, tmuxName) {
  return `${machineId}/${tmuxName}`
}

export function draftOf(id) {
  return drafts.get(id) || ''
}

export function keepDraft(id, text) {
  if (text) {
    drafts.set(id, text)
  } else {
    drafts.delete(id)
    agents.delete(id)
  }
}

export function dictatedFor(id, agent) {
  if (drafts.has(id) && !agents.has(id)) {
    agents.set(id, agent)
  }
}

export function strayed(id, kind) {
  return agents.has(id) && agents.get(id) !== kind
}

export function typedText(text) {
  return text.replace(/\r\n?/g, '\n').replace(/[^\P{Cc}\n\t]/gu, '').trimEnd()
}

export function spokenText(heard) {
  return String(heard ?? '').replace(/\p{Cf}+/gu, '').replace(/[\p{Cc}\u2028\u2029]+/gu, ' ').trim()
}

export function withSpoken(draft, heard) {
  const spoken = spokenText(heard)
  if (!spoken) {
    return draft
  }
  return !draft || /\s$/.test(draft) ? `${draft}${spoken}` : `${draft} ${spoken}`
}

export function holdReason(status, tab) {
  if (status?.state !== 'ok' || !tab || (tab.engine && !listsEngineTabs(status.needs))) {
    return 'unread'
  }
  return tab.state?.name === 'waiting' ? 'waiting' : ''
}

export function oneLine(text) {
  return text.replace(/\s*\n\s*/g, ' ')
}

export function spaced(text, before) {
  return before.trim() ? ` ${text}` : text
}
