import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { errorKey } from './errors'
import { SEND_WAIT_MS } from './holdRead'
import { draftOf } from './prompt'
import { offersSend } from './promptControl'
import { until } from './until'

export { SEND_WAIT_MS }
export const MOST_FAILURES = 2
export const HUSH_MARGIN_MS = 150
export const REDRAW_WAIT_MS = 3000
const REDRAW_STEP_MS = 100
const BLOCKING = ['waiting', 'agent', 'terminal', 'prompt', 'screen', 'unread', 'typed', 'unsent']
const ENDINGS = { dictation_failed: 'listening.failed', dictation_denied: 'errors.microphone_denied' }

let leaveOwner = () => {}

const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

export function useFreeListening({ listen, halt, hush, watchAway = () => () => {}, play, soundLength, rest, accept, hear, submit, abandon, typed, panes, shown, idOf, kindOf, waits, busy = () => false, keptFor, report }) {
  const target = shallowRef(null)
  const phase = ref('off')
  const mode = ref(0)
  const transcribing = ref(false)
  const sending = ref(false)
  const sentences = []
  let mic = 0
  let failures = 0
  let greeted = false
  let serving = false
  let unwatch = null

  const awake = computed(() => target.value?.tmuxName ?? '')
  const wanted = () => Boolean(target.value) && shown() === target.value.id && !waits(target.value.tmuxName) && !busy()

  function release(over) {
    mic += 1
    transcribing.value = false
    hear(target.value?.tmuxName, '')
    halt(over).catch((err) => console.error(err))
  }

  async function sound(name) {
    const length = soundLength(name)
    if (!length) {
      return
    }
    const asked = mode.value
    try {
      await hush(length + HUSH_MARGIN_MS)
    } catch (err) {
      console.error(err)
      return
    }
    if (asked === mode.value) {
      await play(name)
    }
  }

  function refuse(reason) {
    report(reason)
    return sound('unsent')
  }

  function end(reason = '', { audible = Boolean(reason), resting = true } = {}) {
    if (!target.value) {
      return
    }
    const { tmuxName } = target.value
    unwatch?.()
    unwatch = null
    if (sending.value) {
      abandon(tmuxName)
    }
    mode.value += 1
    release(true)
    sentences.splice(0).forEach(({ text }) => accept(tmuxName, text, { kind: kindOf(tmuxName), drop: true }))
    target.value = null
    phase.value = 'off'
    sending.value = false
    if (reason) {
      report(reason)
    }
    if (audible) {
      play('ended')
    }
    if (resting) {
      rest()
    }
  }

  function start(tmuxName) {
    leaveOwner()
    leaveOwner = () => end('', { resting: false })
    target.value = { tmuxName, id: idOf(tmuxName) }
    failures = 0
    greeted = false
    phase.value = 'paused'
    report('')
    unwatch = watchAway(() => end('listening.left'))
    follow()
  }

  function follow() {
    if (!target.value) {
      return
    }
    if (wanted()) {
      if (phase.value === 'paused') {
        open()
      }
    } else if (phase.value !== 'paused') {
      const lost = transcribing.value && waits(target.value.tmuxName)
      phase.value = 'paused'
      release(false)
      if (lost) {
        refuse('listening.unsentWaiting')
      }
    }
  }

  function opened() {
    if (globalThis.document?.visibilityState === 'hidden') {
      end('listening.left')
      return
    }
    phase.value = 'listening'
    if (!greeted) {
      greeted = true
      sound('start')
    }
  }

  function missed(code) {
    failures += 1
    if (failures >= MOST_FAILURES) {
      end('listening.failed')
    } else {
      refuse(errorKey({ code }))
    }
  }

  function eventsOf(current) {
    const whileCurrent = (act) => (value) => current() && act(value)
    return {
      ready: whileCurrent(opened),
      transcribing: whileCurrent((on) => (transcribing.value = on)),
      partial: whileCurrent((text) => {
        failures = 0
        hear(target.value.tmuxName, text)
      }),
      sentence: whileCurrent((text) => {
        failures = 0
        sentences.push({ tmuxName: target.value.tmuxName, text })
        serve()
      }),
      failed: whileCurrent(missed)
    }
  }

  async function open() {
    mic += 1
    const asked = mic
    const current = () => asked === mic
    phase.value = 'starting'
    panes()[target.value.tmuxName]?.hush?.()
    try {
      const ending = await listen(eventsOf(current))
      if (current()) {
        end(ending === 'left' ? 'listening.left' : '', { audible: true })
      }
    } catch (err) {
      console.error(err)
      if (current()) {
        end(ENDINGS[err?.code] ?? errorKey(err))
      }
    }
  }

  async function serve() {
    if (serving) {
      return
    }
    serving = true
    while (sentences.length) {
      try {
        await converse(sentences.shift())
      } catch (err) {
        console.error(err)
      }
    }
    serving = false
  }

  function obstacle(tmuxName) {
    const id = idOf(tmuxName)
    if (shown() !== id) {
      return { park: 'unsent', reason: 'listening.unsentKept' }
    }
    if (!panes()[tmuxName]?.ready) {
      return { park: 'unsent', reason: 'listening.unsent' }
    }
    if (panes()[tmuxName].input() === 'text') {
      return { park: 'typed', reason: '' }
    }
    return draftOf(id) ? { park: keptFor(tmuxName) || 'unsent', reason: '' } : null
  }

  async function converse({ tmuxName, text }) {
    const asked = mode.value
    const current = () => asked === mode.value
    const waiting = waits(tmuxName)
    const held = waiting ? null : obstacle(tmuxName)
    report('')
    const taken = accept(tmuxName, text, { kind: kindOf(tmuxName), turn: true, drop: waiting, park: held?.park })
    if (taken === 'annulled') {
      await sound('cancelled')
    } else if (taken === 'dropped') {
      await refuse('listening.unsentWaiting')
    } else if (taken === 'kept') {
      await (held ? refuse(held.reason) : deliver(tmuxName, current))
    }
  }

  async function deliver(tmuxName, current) {
    const id = idOf(tmuxName)
    sending.value = true
    const sent = await send(tmuxName, current)
    if (!sent) {
      abandon(tmuxName)
    }
    if (!current()) {
      return
    }
    if (sent) {
      await sound('sent')
      await redrawn(tmuxName, current)
    } else if (!typed(tmuxName) && !draftOf(id)) {
      await sound('cancelled')
    } else {
      await refuse(unsent(tmuxName))
    }
    if (current()) {
      sending.value = false
    }
  }

  async function redrawn(tmuxName, current) {
    for (let waited = 0; waited < REDRAW_WAIT_MS && current() && panes()[tmuxName]?.input() === 'text'; waited += REDRAW_STEP_MS) {
      await pause(REDRAW_STEP_MS)
    }
  }

  function unsent(tmuxName) {
    if (waits(tmuxName)) {
      return 'listening.unsentWaiting'
    }
    return typed(tmuxName) ? 'listening.unsentPasted' : 'listening.unsentKept'
  }

  async function send(tmuxName, current) {
    const id = idOf(tmuxName)
    const left = () => !current() || shown() !== id
    const blocked = () => left() || BLOCKING.includes(keptFor(tmuxName))
    await until(() => typed(tmuxName) || !draftOf(id) || blocked(), SEND_WAIT_MS)
    if (!typed(tmuxName) || left()) {
      return false
    }
    const touched = () => panes()[tmuxName]?.edits?.() > 0
    await until(() => left() || touched() || Boolean(panes()[tmuxName]?.sendable), SEND_WAIT_MS)
    if (left() || touched() || !panes()[tmuxName]?.sendable) {
      return false
    }
    return submit(tmuxName, { still: () => !left() && !touched(), known: true, wait: SEND_WAIT_MS })
  }

  function onVisibility() {
    const asking = phase.value === 'starting' && !greeted
    if (document.visibilityState === 'hidden' && !asking) {
      end('listening.left')
    }
  }

  watch(wanted, follow)
  watch(
    () => target.value && offersSend(kindOf(target.value.tmuxName)),
    (fits) => fits === false && end('listening.agent')
  )
  globalThis.document?.addEventListener?.('visibilitychange', onVisibility)
  onScopeDispose(() => {
    globalThis.document?.removeEventListener?.('visibilitychange', onVisibility)
    end()
  })

  return { awake, phase, transcribing, sending, start, end }
}
