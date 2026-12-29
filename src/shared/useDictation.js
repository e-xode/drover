import { computed, reactive, ref, watch } from 'vue'
import { errorKey } from './errors'
import { draftOf, keepDraft, typedText, withSpoken } from './prompt'

export const CLOSED_AT_ONCE_MS = 1000

export function useDictation({ dictate, readHold, panes, scope, tabs, idOf, status, report, now = () => performance.now() }) {
  const listening = ref(false)
  const delivering = new Set()
  const unread = reactive(new Set())

  function takes(tab) {
    const stale = Boolean(tab.state) && status()?.state !== 'ok'
    return Boolean(panes()[tab.tmuxName]?.attached) && tab.state?.name !== 'waiting' && !stale
  }

  const ready = computed(() =>
    tabs()
      .filter((tab) => draftOf(idOf(tab.tmuxName)) && takes(tab))
      .map((tab) => tab.tmuxName)
  )

  function keeps(tmuxName) {
    const tab = tabs().find((item) => item.tmuxName === tmuxName)
    const id = idOf(tmuxName)
    return Boolean(tab && draftOf(id)) && (!takes(tab) || unread.has(id))
  }

  async function deliver(tmuxName) {
    const id = idOf(tmuxName)
    if (delivering.has(id)) {
      return
    }
    delivering.add(id)
    unread.delete(id)
    const pane = panes()[tmuxName]
    const reported = Boolean(tabs().find((item) => item.tmuxName === tmuxName)?.state)
    const held = await readHold(tmuxName)
    delivering.delete(id)
    const text = typedText(draftOf(id))
    if (held === 'unread' && reported) {
      unread.add(id)
    } else if (held !== 'waiting' && text && pane?.insert?.(text)) {
      keepDraft(id, '')
    }
  }

  async function listen(tmuxName) {
    const id = idOf(tmuxName)
    panes()[tmuxName]?.hush?.()
    listening.value = true
    report('')
    const asked = now()
    try {
      const heard = await dictate()
      if (heard === null && now() - asked < CLOSED_AT_ONCE_MS) {
        report('errors.dictation_failed')
      }
      keepDraft(id, withSpoken(draftOf(id), heard))
    } catch (err) {
      console.error(err)
      report(errorKey(err))
    }
    listening.value = false
  }

  watch(
    () => ready.value.join(' '),
    () => ready.value.forEach(deliver),
    { immediate: true }
  )

  watch(status, () => ready.value.filter((name) => unread.has(idOf(name))).forEach(deliver))

  watch(
    () => ({ key: scope(), names: tabs().map((tab) => tab.tmuxName) }),
    (now, before) => {
      if (now.key === before.key) {
        before.names.filter((name) => !now.names.includes(name)).forEach((name) => keepDraft(idOf(name), ''))
      }
    }
  )

  return { listening, listen, keeps }
}
