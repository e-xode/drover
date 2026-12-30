import { computed, onScopeDispose, reactive, ref, watch } from 'vue'
import { errorKey } from './errors'
import { draftOf, keepDraft, typedText, withSpoken } from './prompt'

export const CLOSED_AT_ONCE_MS = 1000

export function useDictation({ dictate, halt, drop, shown, readHold, reports, panes, scope, tabs, idOf, status, report, now = () => performance.now() }) {
  const phase = ref('')
  const listening = computed(() => phase.value !== '')
  const recording = computed(() => phase.value === 'recording')
  const ending = computed(() => phase.value === 'ending')
  let target = null
  let disposed = false
  const delivering = reactive(new Map())
  const unread = reactive(new Set())

  function takes(tab) {
    const stale = Boolean(tab.state) && status()?.state !== 'ok'
    const pane = panes()[tab.tmuxName]
    return Boolean(pane?.attached) && !pane.awaitsPrompt && tab.state?.name !== 'waiting' && !stale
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

  function delivers(tmuxName) {
    return delivering.get(idOf(tmuxName)) === true
  }

  async function deliver(tmuxName) {
    const id = idOf(tmuxName)
    if (delivering.has(id)) {
      return
    }
    delivering.set(id, !unread.has(id))
    const pane = panes()[tmuxName]
    const reported = reports(tmuxName)
    const held = await readHold(tmuxName)
    delivering.delete(id)
    unread.delete(id)
    const text = typedText(draftOf(id))
    if (held === 'unread' && reported) {
      unread.add(id)
    } else if (held !== 'waiting' && text && pane?.insert?.(text)) {
      keepDraft(id, '')
    }
  }

  function end(ask) {
    if (!recording.value) {
      return
    }
    phase.value = 'ending'
    ask().catch((err) => console.error(err))
  }

  function stop() {
    end(halt)
  }

  function cancel() {
    end(drop)
  }

  function follow() {
    if (!recording.value) {
      return
    }
    if (scope() === target.scope && !tabs().some((tab) => tab.tmuxName === target.tmuxName)) {
      cancel()
    } else if (disposed || shown() !== target.id) {
      stop()
    }
  }

  async function listen(tmuxName) {
    if (phase.value) {
      return
    }
    const id = idOf(tmuxName)
    target = { tmuxName, id, scope: scope() }
    panes()[tmuxName]?.hush?.()
    phase.value = 'starting'
    report('')
    const asked = now()
    let began = false
    let left = false
    try {
      const heard = await dictate({
        recording: () => {
          began = true
          phase.value = 'recording'
          follow()
        },
        dropped: () => (left = true)
      })
      if (heard === null && !began && !left && now() - asked < CLOSED_AT_ONCE_MS) {
        report('errors.dictation_failed')
      }
      keepDraft(id, withSpoken(draftOf(id), heard))
    } catch (err) {
      console.error(err)
      report(errorKey(err))
    }
    phase.value = ''
  }

  watch(() => `${shown()} ${tabs().map((tab) => tab.tmuxName).join(' ')}`, follow)

  onScopeDispose(() => {
    disposed = true
    stop()
  })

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

  return { listening, recording, ending, listen, stop, cancel, keeps, delivers }
}
