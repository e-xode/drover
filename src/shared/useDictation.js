import { computed, onScopeDispose, reactive, ref, watch } from 'vue'
import { errorKey } from './errors'
import { SEND_WAIT_MS } from './holdRead'
import { dictatedFor, draftOf, keepDraft, spokenText, strayed, typedText, withSpoken } from './prompt'
import { offersSend } from './promptControl'
import { endsWithCancel } from './spokenCancel'

export const CLOSED_AT_ONCE_MS = 1000
const COMMAND_LEAD = /^\s*[!/]/

export function useDictation({ dictate, halt, drop, shown, readHold, reports, panes, scope, tabs, idOf, status, report, batch = () => false, now = () => performance.now() }) {
  const phase = ref('')
  const listening = computed(() => phase.value !== '')
  const recording = computed(() => phase.value === 'recording')
  const ending = computed(() => phase.value === 'ending')
  let target = null
  let discarded = false
  let disposed = false
  const delivering = reactive(new Map())
  const unread = reactive(new Set())
  const parked = reactive(new Map())
  const typed = reactive(new Set())
  const turns = new Set()
  const answers = new Set()

  function waitsElsewhere(tab, answer = answers.has(idOf(tab.tmuxName))) {
    return tab.state?.name === 'waiting' && !(answer && panes()[tab.tmuxName]?.answerRow)
  }

  function takes(tab) {
    const stale = Boolean(tab.state) && status()?.state !== 'ok'
    const pane = panes()[tab.tmuxName]
    return Boolean(pane?.attached) && !pane.pasteBlocked && !waitsElsewhere(tab) && !stale && !strayed(idOf(tab.tmuxName), tab.kind)
  }

  const ready = computed(() =>
    tabs()
      .filter((tab) => draftOf(idOf(tab.tmuxName)) && !parked.has(idOf(tab.tmuxName)) && takes(tab))
      .map((tab) => tab.tmuxName)
  )

  const tabNamed = (tmuxName) => tabs().find((item) => item.tmuxName === tmuxName)

  function reasonOf(tab, id) {
    if (strayed(id, tab.kind)) {
      return 'agent'
    }
    if (waitsElsewhere(tab)) {
      return 'waiting'
    }
    if (parked.has(id)) {
      return parked.get(id)
    }
    if (takes(tab)) {
      return unread.has(id) ? 'unread' : ''
    }
    const pane = panes()[tab.tmuxName]
    return pane?.attached ? pane.pasteBlocked || 'unread' : 'terminal'
  }

  function keptFor(tmuxName) {
    const tab = tabNamed(tmuxName)
    const id = idOf(tmuxName)
    return tab && draftOf(id) ? reasonOf(tab, id) : ''
  }

  function forget(id) {
    unread.delete(id)
    parked.delete(id)
    typed.delete(id)
    turns.delete(id)
    answers.delete(id)
  }

  function abandon(tmuxName) {
    const id = idOf(tmuxName)
    if (draftOf(id) && turns.has(id) && !parked.has(id)) {
      parked.set(id, 'unsent')
    }
  }

  function discard(tmuxName) {
    const id = idOf(tmuxName)
    keepDraft(id, '')
    forget(id)
    panes()[tmuxName]?.releasePaste?.()
  }

  function delivers(tmuxName) {
    return delivering.get(idOf(tmuxName)) === true
  }

  function hasTyped(tmuxName) {
    return typed.has(idOf(tmuxName))
  }

  function preview(tmuxName, text) {
    panes()[tmuxName]?.preview?.(text)
  }

  async function deliver(tmuxName) {
    const id = idOf(tmuxName)
    if (delivering.has(id)) {
      return
    }
    delivering.set(id, !unread.has(id))
    const pane = panes()[tmuxName]
    const reported = reports(tmuxName)
    const held = await readHold(tmuxName, turns.has(id) ? SEND_WAIT_MS : undefined)
    delivering.delete(id)
    unread.delete(id)
    const text = typedText(draftOf(id))
    const answer = answers.has(id)
    const kind = tabNamed(tmuxName)?.kind
    if (turns.has(id)) {
      if (text && !parked.has(id)) {
        handOver(id, kind, pane, held, text)
      }
    } else if (held === 'unread' && reported) {
      unread.add(id)
    } else if ((held !== 'waiting' || (answer && pane?.holdsAnswerRow?.())) && text && !strayed(id, kind) && pane?.insert?.(text, { answer })) {
      keepDraft(id, '')
      answers.delete(id)
    }
    preview(tmuxName, '')
  }

  function refusedBy(id, kind, pane, held, text) {
    if (held) {
      return held === 'unread' ? 'unread' : 'unsent'
    }
    if (strayed(id, kind)) {
      return 'agent'
    }
    if (COMMAND_LEAD.test(text)) {
      return 'unsent'
    }
    const input = pane?.input?.()
    if (input !== 'empty') {
      return input === 'text' ? 'typed' : 'prompt'
    }
    return pane.insert(text) ? '' : pane.pasteBlocked || 'prompt'
  }

  function handOver(id, kind, pane, held, text) {
    const reason = refusedBy(id, kind, pane, held, text)
    if (reason) {
      parked.set(id, reason)
      return
    }
    turns.delete(id)
    typed.add(id)
    keepDraft(id, '')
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
    if (phase.value === 'starting') {
      discarded = true
      drop().catch((err) => console.error(err))
    } else if (ending.value && batch()) {
      discarded = true
      preview(target.tmuxName, '')
      drop().catch((err) => console.error(err))
    } else if (recording.value || ending.value) {
      discarded = true
      preview(target.tmuxName, '')
      end(drop)
    }
  }

  function follow() {
    if (!recording.value) {
      return
    }
    if (scope() === target.scope && !tabs().some((tab) => tab.tmuxName === target.tmuxName)) {
      cancel()
    } else if (disposed || shown() !== target.id) {
      preview(target.tmuxName, '')
      stop()
    }
  }

  function waitsOutOfReach(tmuxName, answer) {
    const tab = tabNamed(tmuxName)
    return Boolean(tab) && waitsElsewhere(tab, answer)
  }

  function hear(tmuxName, text, answer = false) {
    const held = waitsOutOfReach(tmuxName, answer)
    const fits = shown() === idOf(tmuxName) && !held
    preview(tmuxName, fits ? spokenText(text) : '')
  }

  function accept(tmuxName, heard, { kind, turn = false, drop = false, park = '', answer = false }) {
    const id = idOf(tmuxName)
    const said = spokenText(heard)
    if (turn && endsWithCancel(said)) {
      preview(tmuxName, '')
      return 'annulled'
    }
    if (drop) {
      preview(tmuxName, '')
      return 'dropped'
    }
    if (said && strayed(id, kind)) {
      keepDraft(id, '')
    }
    const queued = ready.value.includes(tmuxName)
    const alone = !draftOf(id) || answers.has(id)
    if (said) {
      if (answer && alone) {
        answers.add(id)
      } else {
        answers.delete(id)
      }
      parked.delete(id)
      typed.delete(id)
      if (turn) {
        turns.add(id)
      } else {
        turns.delete(id)
      }
    }
    keepDraft(id, withSpoken(draftOf(id), heard))
    if (offersSend(kind)) {
      dictatedFor(id, kind)
    }
    if (said && park) {
      parked.set(id, park)
    }
    if (queued || !ready.value.includes(tmuxName)) {
      preview(tmuxName, '')
    }
    return said ? 'kept' : 'nothing'
  }

  async function listen(tmuxName, { began: onBegan = () => {} } = {}) {
    if (phase.value) {
      return 'failed'
    }
    const id = idOf(tmuxName)
    const kind = tabNamed(tmuxName)?.kind
    const answer = Boolean(panes()[tmuxName]?.holdsAnswerRow?.())
    target = { tmuxName, id, scope: scope(), answer }
    discarded = false
    const partial = (text) => hear(tmuxName, !discarded && tabNamed(tmuxName)?.kind === kind ? text : '', answer)
    panes()[tmuxName]?.hush?.()
    typed.delete(id)
    phase.value = 'starting'
    report('')
    const asked = now()
    let began = false
    let left = false
    let outcome
    try {
      const events = {
        recording: () => {
          began = true
          phase.value = 'recording'
          if (discarded) {
            end(drop)
            return
          }
          onBegan()
          follow()
        },
        dropped: () => (left = true),
        partial,
        ending: () => {
          if (phase.value === 'recording') {
            phase.value = 'ending'
          }
        }
      }
      const heard = await dictate(events)
      const unanswered = heard === null && !began && !left && now() - asked < CLOSED_AT_ONCE_MS
      if (unanswered) {
        report('errors.dictation_failed')
      } else if (heard === '' && !discarded) {
        report('errors.dictation_nothing')
      }
      const taken = accept(tmuxName, heard, { kind, answer, drop: discarded })
      if (taken === 'dropped') {
        outcome = 'cancelled'
      } else if (unanswered) {
        outcome = 'failed'
      } else {
        outcome = taken
      }
    } catch (err) {
      console.error(err)
      preview(tmuxName, '')
      if (discarded) {
        phase.value = ''
        return 'cancelled'
      }
      outcome = err?.code === 'dictation_nothing' ? 'nothing' : 'failed'
      report(err?.code === 'dictation_denied' && batch() ? 'errors.microphone_denied' : errorKey(err))
    }
    phase.value = ''
    return outcome
  }

  watch(() => `${shown()} ${tabs().map((tab) => tab.tmuxName).join(' ')}`, follow)

  watch(
    () => listening.value && waitsOutOfReach(target.tmuxName, target.answer),
    (waits) => waits && preview(target.tmuxName, '')
  )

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
        before.names.filter((name) => !now.names.includes(name)).forEach((name) => {
          keepDraft(idOf(name), '')
          forget(idOf(name))
        })
      }
    }
  )

  return { listening, recording, ending, listen, accept, hear, stop, cancel, keptFor, discard, abandon, delivers, hasTyped }
}
