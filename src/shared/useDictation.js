import { computed, ref, watch } from 'vue'
import { errorKey } from './errors'
import { draftOf, keepDraft, typedText, withSpoken } from './prompt'

export function useDictation({ dictate, readHold, panes, scope, tabs, idOf, report }) {
  const listening = ref(false)
  const delivering = new Set()

  const ready = computed(() =>
    tabs()
      .filter((tab) => draftOf(idOf(tab.tmuxName)) && panes()[tab.tmuxName]?.attached && tab.state?.name !== 'waiting')
      .map((tab) => tab.tmuxName)
  )

  async function deliver(tmuxName) {
    const id = idOf(tmuxName)
    if (delivering.has(id)) {
      return
    }
    delivering.add(id)
    const pane = panes()[tmuxName]
    const held = await readHold(tmuxName)
    delivering.delete(id)
    const text = typedText(draftOf(id))
    if (held !== 'waiting' && text && pane?.insert?.(text)) {
      keepDraft(id, '')
    }
  }

  async function listen(tmuxName) {
    const id = idOf(tmuxName)
    panes()[tmuxName]?.hush?.()
    listening.value = true
    report('')
    try {
      const heard = await dictate()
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

  watch(
    () => ({ key: scope(), names: tabs().map((tab) => tab.tmuxName) }),
    (now, before) => {
      if (now.key === before.key) {
        before.names.filter((name) => !now.names.includes(name)).forEach((name) => keepDraft(idOf(name), ''))
      }
    }
  )

  return { listening, listen }
}
