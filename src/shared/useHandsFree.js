import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { errorKey } from './errors'
import { SEND_WAIT_MS } from './holdRead'
import { draftOf } from './prompt'
import { offersSend } from './promptControl'
import { until } from './until'

export { SEND_WAIT_MS }
export const IDLE_MS = 30 * 60 * 1000
export const MOST_FAILURES = 2
const BLOCKING = ['waiting', 'agent', 'terminal', 'prompt', 'screen', 'unread', 'typed', 'unsent']
const HEARING = ['waiting', 'dictating', 'sending']
const owner = shallowRef(null)
let watching = null

export function useHandsFree({ watchKeyword, stopKeyword, watchAway = () => () => {}, keyword, play, rest, listen, cancel, submit, discard, abandon, typed, panes, shown, idOf, kindOf, waits, keptFor, report }) {
  const self = Symbol('hands-free')
  const target = shallowRef(null)
  const phase = ref('off')
  const round = ref(0)
  const own = new Map()
  let idle = null
  let failures = 0
  let halted = Promise.resolve()
  let unwatch = null

  const awake = computed(() => target.value?.tmuxName ?? '')
  const hearing = computed(() => HEARING.includes(phase.value))

  function halt(forget) {
    halted = stopKeyword(forget).catch((err) => console.error(err))
  }

  function rearm() {
    clearTimeout(idle)
    idle = setTimeout(() => end('handsFree.idle'), IDLE_MS)
  }

  function end(reason = '', { resting = true, sound = Boolean(reason) } = {}) {
    if (!target.value) {
      return
    }
    unwatch?.()
    unwatch = null
    const dictating = phase.value === 'dictating'
    if (phase.value === 'sending') {
      abandon(target.value.tmuxName)
    }
    target.value = null
    phase.value = 'off'
    round.value += 1
    clearTimeout(idle)
    halt(true)
    if (dictating) {
      cancel()
    }
    if (reason) {
      report(reason)
    }
    if (sound) {
      play('ended')
    }
    if (resting && owner.value === self) {
      rest()
    }
  }

  function start(tmuxName) {
    end('', { resting: false })
    owner.value = self
    target.value = { tmuxName, id: idOf(tmuxName) }
    failures = 0
    phase.value = 'paused'
    report('')
    unwatch = watchAway(() => end('handsFree.left'))
    rearm()
    follow()
  }

  function follow() {
    if (!target.value) {
      return
    }
    const here = shown() === target.value.id
    if (here && phase.value === 'paused') {
      hearKeyword()
    } else if (!here && ['starting', 'waiting'].includes(phase.value)) {
      round.value += 1
      phase.value = 'paused'
      halt(false)
    }
  }

  function opened(asked, current) {
    if (!current()) {
      if (watching === asked) {
        halt(!target.value)
      }
    } else if (globalThis.document?.visibilityState === 'hidden') {
      end('handsFree.left')
    } else {
      phase.value = 'waiting'
    }
  }

  async function hearKeyword() {
    round.value += 1
    const mine = round.value
    const current = () => mine === round.value
    phase.value = 'starting'
    await halted
    if (!current()) {
      return
    }
    const asked = Symbol('watch')
    watching = asked
    try {
      const heard = await watchKeyword(keyword(), { ready: () => opened(asked, current) })
      if (!current()) {
        return
      }
      if (!heard) {
        end('handsFree.left')
        return
      }
    } catch (err) {
      console.error(err)
      if (current()) {
        end(errorKey(err))
      }
      return
    }
    await converse(target.value.tmuxName, current)
    if (current()) {
      phase.value = 'paused'
      follow()
    }
  }

  async function refuse(reason) {
    report(reason)
    await play('unsent')
  }

  function refusal(tmuxName) {
    if (waits(tmuxName)) {
      return 'handsFree.unsentWaiting'
    }
    if (!panes()[tmuxName]?.ready) {
      return 'handsFree.unsent'
    }
    const id = idOf(tmuxName)
    const draft = draftOf(id)
    if (draft && draft !== own.get(id)) {
      return 'handsFree.unsentDraft'
    }
    if (draft) {
      discard(tmuxName)
    }
    const input = panes()[tmuxName].input()
    if (input === 'empty') {
      return ''
    }
    return input === 'text' ? 'handsFree.unsentTyped' : 'handsFree.unsentHidden'
  }

  async function converse(tmuxName, current) {
    rearm()
    const refused = refusal(tmuxName)
    if (refused) {
      await refuse(refused)
      return
    }
    phase.value = 'dictating'
    const id = idOf(tmuxName)
    const outcome = await listen(tmuxName, { handsFree: true, began: () => play('heard') })
    if (outcome === 'kept') {
      own.set(id, draftOf(id))
    }
    if (!current()) {
      abandon(tmuxName)
      return
    }
    if (outcome === 'refused') {
      end('', { sound: true })
      return
    }
    if (outcome === 'failed') {
      failures += 1
      if (failures >= MOST_FAILURES) {
        end('handsFree.failed')
      } else {
        await play('unsent')
      }
      return
    }
    failures = 0
    if (outcome !== 'kept') {
      await play('cancelled')
      return
    }
    phase.value = 'sending'
    const sent = await send(tmuxName, current)
    if (!sent) {
      abandon(tmuxName)
    }
    if (!current()) {
      return
    }
    if (sent) {
      await play('sent')
    } else if (!typed(tmuxName) && !draftOf(id)) {
      await play('cancelled')
    } else {
      await refuse(unsent(tmuxName))
    }
  }

  function unsent(tmuxName) {
    if (waits(tmuxName)) {
      return 'handsFree.unsentWaiting'
    }
    return typed(tmuxName) ? 'handsFree.unsentPasted' : 'handsFree.unsentKept'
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
    if (document.visibilityState === 'hidden' && phase.value !== 'starting') {
      end('handsFree.left')
    }
  }

  watch(shown, follow)
  watch(owner, (now) => now !== self && end())
  watch(
    () => target.value && offersSend(kindOf(target.value.tmuxName)),
    (fits) => fits === false && end('handsFree.agent')
  )
  globalThis.document?.addEventListener?.('visibilitychange', onVisibility)
  onScopeDispose(() => {
    globalThis.document?.removeEventListener?.('visibilitychange', onVisibility)
    end()
  })

  return { awake, hearing, phase, start, end }
}
