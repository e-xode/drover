import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { ECHO, echoes } from './echo'
import { errorKey } from './errors'
import { SEND_WAIT_MS } from './holdRead'
import { draftOf } from './prompt'
import { offersSend } from './promptControl'
import { until } from './until'

export { SEND_WAIT_MS }
export const MOST_FAILURES = 2
export const REDRAW_WAIT_MS = 3000
const REDRAW_STEP_MS = 100
export const PARTIAL_STALE_MS = 8000
const BLOCKING = ['waiting', 'agent', 'terminal', 'prompt', 'screen', 'unread', 'typed', 'unsent']
const ENDINGS = { dictation_failed: 'listening.failed', dictation_denied: 'errors.microphone_denied' }

let leaveOwner = () => {}

const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

export function useFreeListening({ listen, halt, hush, watchAway = () => () => {}, play, rest, accept, hear, submit, abandon, typed, panes, shown, idOf, kindOf, waits, busy = () => false, muted = () => false, destination = () => '', goesOn = () => false, noted = () => {}, keptFor, report }) {
  const target = shallowRef(null)
  const phase = ref('off')
  const mode = ref(0)
  const transcribing = ref(false)
  const sending = ref(false)
  const voiced = ref(false)
  const halfSaid = ref(false)
  const talking = computed(() => voiced.value || halfSaid.value)
  const turns = ref(0)
  const taken = ref(false)
  const sentences = []
  let watching = null
  let echoOf = ''
  let deaf = false
  let mic = 0
  let failures = 0
  let greeted = false
  let serving = false
  let unwatchAway = null
  let closing = Promise.resolve()
  let stale = null

  const awake = computed(() => target.value?.tmuxName ?? '')
  const eligible = () => Boolean(target.value) && shown() === target.value.id && !waits(target.value.tmuxName) && !busy()
  const wanted = () => eligible() && (!muted() || taken.value)

  function heardPartly(on) {
    clearTimeout(stale)
    halfSaid.value = on
    if (on) {
      stale = setTimeout(() => (halfSaid.value = false), PARTIAL_STALE_MS)
    }
  }

  function release(over) {
    watching?.settle(false)
    watching = null
    mic += 1
    transcribing.value = false
    voiced.value = false
    heardPartly(false)
    hear(target.value?.tmuxName, '')
    closing = halt(over)
    closing.catch((err) => console.error(err))
  }

  function closed() {
    taken.value = false
    echoOf = ''
    if (watching) {
      release(false)
    }
    follow()
    return closing
  }

  function unwatch() {
    if (!watching || watching.heard) {
      return
    }
    noted(watching.ready ? { why: 'short', ms: watching.best } : { why: 'closed' })
    release(false)
  }

  function leaveWatch() {
    if (watching?.heard) {
      release(false)
    } else {
      unwatch()
    }
  }

  function overhear(onVoice, spoken) {
    if (deaf || phase.value !== 'paused' || !eligible()) {
      return Promise.resolve(false)
    }
    mic += 1
    const asked = mic
    const heard = { onVoice, spoken, goesOn: goesOn(), ready: false, heard: false, best: 0 }
    watching = heard
    return new Promise((settle) => {
      heard.settle = settle
      attend(heard, () => asked === mic)
    })
  }

  function interrupted(heard) {
    heard.ready = true
    heard.heard = true
    heard.settle(true)
    echoOf = heard.spoken
    greeted = true
    if (heard.goesOn) {
      watching = null
      panes()[target.value.tmuxName]?.hush?.()
      phase.value = 'listening'
    }
    taken.value = true
    noted({ why: 'interrupted' })
    heard.onVoice()
  }

  async function attend(heard, current) {
    const events = {
      ...eventsOf(current),
      ready: () => {
        if (current()) {
          heard.ready = true
          heard.settle(true)
        }
      },
      watched: (milliseconds) => current() && (heard.best = milliseconds),
      interrupted: () => current() && !heard.heard && interrupted(heard)
    }
    try {
      const ending = await listen(events, { watch: 'reading' })
      if (current()) {
        watchEnded(heard, ending)
      }
    } catch (err) {
      console.error(err)
      if (current()) {
        watchFailed(heard, err)
      }
    }
  }

  function watchEnded(heard, ending) {
    if (ending === 'left') {
      end('listening.left', { audible: true })
    } else if (heard.heard && heard.goesOn) {
      end('', { audible: true })
    } else {
      dropWatch(heard)
    }
  }

  function watchFailed(heard, err) {
    if (heard.heard && heard.goesOn) {
      end(ENDINGS[err?.code] ?? errorKey(err))
    } else {
      dropWatch(heard)
    }
  }

  function dropWatch(heard) {
    if (!heard.heard) {
      noted({ why: 'closed' })
    }
    heard.settle(false)
    watching = null
    follow()
  }

  function sound(name) {
    const asked = mode.value
    return play(name, async (milliseconds) => {
      try {
        await hush(milliseconds)
      } catch (err) {
        console.error(err)
        return false
      }
      return asked === mode.value
    })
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
    unwatchAway?.()
    unwatchAway = null
    if (sending.value) {
      abandon(tmuxName)
    }
    mode.value += 1
    taken.value = false
    echoOf = ''
    release(true)
    sentences.splice(0).forEach(({ text }) => accept(tmuxName, text, { kind: kindOf(tmuxName), drop: true }))
    target.value = null
    phase.value = 'off'
    sending.value = false
    if (reason) {
      report(reason)
    }
    if (audible) {
      play('ended', hush)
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
    deaf = false
    phase.value = 'paused'
    report('')
    unwatchAway = watchAway(() => end('listening.left'))
    follow()
  }

  function follow() {
    if (!target.value) {
      return
    }
    if (wanted()) {
      if (phase.value === 'paused' && !watching) {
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
        heardPartly(Boolean(text))
        hear(target.value.tmuxName, text)
      }),
      hearing: whileCurrent((on) => (voiced.value = on)),
      sentence: whileCurrent((text) => {
        failures = 0
        heardPartly(false)
        const echo = Boolean(echoOf) && echoes(text, echoOf)
        sentences.push({ tmuxName: target.value.tmuxName, text, echo })
        echoOf = ''
        serve()
        return echo ? ECHO : ''
      }),
      failed: whileCurrent((code) => {
        heardPartly(false)
        missed(code)
      })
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

  function heardItself() {
    deaf = true
    noted({ why: 'echo' })
    return { park: 'unsent', reason: 'listening.unsentEcho' }
  }

  async function converse({ tmuxName, text, echo }) {
    const asked = mode.value
    const current = () => asked === mode.value
    const waiting = waits(tmuxName)
    const itself = echo ? heardItself() : null
    const held = waiting ? null : (itself ?? obstacle(tmuxName))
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
    sending.value = true
    try {
      await sendAndTell(tmuxName, current)
    } finally {
      if (current()) {
        sending.value = false
      }
    }
  }

  async function sendAndTell(tmuxName, current) {
    const id = idOf(tmuxName)
    const sent = await send(tmuxName, current)
    if (!sent) {
      abandon(tmuxName)
    }
    if (!current()) {
      return
    }
    if (sent) {
      turns.value += 1
      await sound('sent')
      await redrawn(tmuxName, current)
    } else if (!typed(tmuxName) && !draftOf(id)) {
      await sound('cancelled')
    } else {
      await refuse(unsent(tmuxName))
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
  watch(eligible, (on) => !on && watching && leaveWatch())
  watch(muted, (on) => !on && (taken.value = false))
  watch(destination, () => end())
  watch(
    () => target.value && offersSend(kindOf(target.value.tmuxName)),
    (fits) => fits === false && end('listening.agent')
  )
  globalThis.document?.addEventListener?.('visibilitychange', onVisibility)
  onScopeDispose(() => {
    globalThis.document?.removeEventListener?.('visibilitychange', onVisibility)
    end()
  })

  return { awake, phase, transcribing, sending, talking, turns, closed, overhear, unwatch, start, end }
}
