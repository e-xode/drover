import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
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

export function useFreeListening({ listen, halt, hush, watchAway = () => () => {}, play, rest, accept, hear, submit, abandon, typed, panes, shown, idOf, kindOf, waits, busy = () => false, muted = () => false, destination = () => '', keptFor, report }) {
  const target = shallowRef(null)
  const phase = ref('off')
  const mode = ref(0)
  const transcribing = ref(false)
  const sending = ref(false)
  const voiced = ref(false)
  const halfSaid = ref(false)
  const talking = computed(() => voiced.value || halfSaid.value)
  const turns = ref(0)
  const sentences = []
  let mic = 0
  let failures = 0
  let greeted = false
  let serving = false
  let unwatch = null
  let closing = Promise.resolve()
  let stale = null
  let forgotten = async () => {}

  const awake = computed(() => target.value?.tmuxName ?? '')
  const wanted = () => Boolean(target.value) && shown() === target.value.id && !waits(target.value.tmuxName) && !busy() && !muted()

  function heardPartly(on) {
    clearTimeout(stale)
    halfSaid.value = on
    if (on) {
      stale = setTimeout(() => (halfSaid.value = false), PARTIAL_STALE_MS)
    }
  }

  function release(over) {
    mic += 1
    transcribing.value = false
    voiced.value = false
    heardPartly(false)
    hear(target.value?.tmuxName, '')
    closing = halt(over)
    closing.catch((err) => console.error(err))
  }

  function closed() {
    follow()
    return closing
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
        heardPartly(Boolean(text))
        hear(target.value.tmuxName, text)
      }),
      hearing: whileCurrent((on) => (voiced.value = on)),
      sentence: whileCurrent((text) => {
        failures = 0
        heardPartly(false)
        sentences.push({ tmuxName: target.value.tmuxName, text })
        serve()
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
    await forgotten(tmuxName)
    return submit(tmuxName, { still: () => !left() && !touched(), known: true, wait: SEND_WAIT_MS })
  }

  function beforeEnter(act) {
    forgotten = act
  }

  function onVisibility() {
    const asking = phase.value === 'starting' && !greeted
    if (document.visibilityState === 'hidden' && !asking) {
      end('listening.left')
    }
  }

  watch(wanted, follow)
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

  return { awake, phase, transcribing, sending, talking, turns, closed, start, end, beforeEnter }
}
