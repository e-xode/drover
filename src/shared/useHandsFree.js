import { computed, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { errorKey } from './errors'
import { draftOf } from './prompt'
import { offersSend } from './promptControl'
import { until } from './until'

export const IDLE_MS = 30 * 60 * 1000
export const SEND_WAIT_MS = 8000
export const MOST_FAILURES = 2
const BLOCKING = ['waiting', 'agent', 'terminal', 'prompt', 'screen']
const HEARING = ['waiting', 'dictating', 'sending']
const owner = shallowRef(null)

export function useHandsFree({ watchKeyword, stopKeyword, keyword, play, listen, cancel, submit, panes, shown, idOf, kindOf, waits, keptFor, report }) {
  const self = Symbol('hands-free')
  const target = shallowRef(null)
  const phase = ref('off')
  let round = 0
  let idle = null
  let failures = 0
  let halted = Promise.resolve()

  const awake = computed(() => target.value?.tmuxName ?? '')
  const hearing = computed(() => HEARING.includes(phase.value))

  function halt(forget) {
    halted = stopKeyword(forget).catch((err) => console.error(err))
  }

  function rearm() {
    clearTimeout(idle)
    idle = setTimeout(() => end('handsFree.idle'), IDLE_MS)
  }

  function end(reason = '') {
    if (!target.value) {
      return
    }
    const dictating = phase.value === 'dictating'
    target.value = null
    phase.value = 'off'
    round += 1
    clearTimeout(idle)
    halt(true)
    if (dictating) {
      cancel()
    }
    if (reason) {
      report(reason)
      play('ended')
    }
  }

  function start(tmuxName) {
    end()
    owner.value = self
    target.value = { tmuxName, id: idOf(tmuxName) }
    failures = 0
    phase.value = 'paused'
    report('')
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
      round += 1
      phase.value = 'paused'
      halt(false)
    }
  }

  async function hearKeyword() {
    round += 1
    const mine = round
    const current = () => mine === round
    phase.value = 'starting'
    await halted
    if (!current()) {
      return
    }
    try {
      const heard = await watchKeyword(keyword(), { ready: () => current() && (phase.value = 'waiting') })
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

  async function converse(tmuxName, current) {
    rearm()
    if (waits(tmuxName)) {
      await refuse('handsFree.unsentWaiting')
      return
    }
    if (!panes()[tmuxName]?.ready) {
      await refuse('handsFree.unsent')
      return
    }
    phase.value = 'dictating'
    const outcome = await listen(tmuxName, { handsFree: true, began: () => play('heard') })
    if (!current()) {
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
    const sent = await send(tmuxName)
    if (!current()) {
      return
    }
    if (sent) {
      await play('sent')
    } else {
      await refuse(waits(tmuxName) ? 'handsFree.unsentWaiting' : 'handsFree.unsentKept')
    }
  }

  async function send(tmuxName) {
    const id = idOf(tmuxName)
    const left = () => shown() !== id
    const blocked = () => left() || BLOCKING.includes(keptFor(tmuxName))
    await until(() => !draftOf(id) || blocked(), SEND_WAIT_MS)
    if (draftOf(id) || left()) {
      return false
    }
    await until(() => left() || Boolean(panes()[tmuxName]?.sendable), SEND_WAIT_MS)
    return !left() && panes()[tmuxName]?.sendable ? submit(tmuxName) : false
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
