import { reactive } from 'vue'

const drafts = reactive(new Map())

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
  }
}

export function typedText(text) {
  return text.replace(/\r\n?/g, '\n').replace(/[^\P{Cc}\n\t]/gu, '').trimEnd()
}

export function spokenText(heard) {
  return String(heard ?? '').replace(/[\p{Cc}\u2028\u2029]+/gu, ' ').trim()
}

export function withSpoken(draft, heard) {
  const spoken = spokenText(heard)
  if (!spoken) {
    return draft
  }
  return !draft || /\s$/.test(draft) ? `${draft}${spoken}` : `${draft} ${spoken}`
}

export function holdReason(status, tab) {
  if (status !== 'ok' || !tab) {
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
