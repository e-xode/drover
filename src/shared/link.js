import { normalizeError, stopsTab } from './errors'
import { asksForPassword } from './keys'

const RETRIED_ALONE = new Set(['timeout', 'unreachable', 'ssh', 'link_lost'])
const MACHINE_RETRY_DELAYS_MS = [5000, 10000, 20000, 40000, 60000]
const PANE_RETRY_DELAYS_MS = [1500, 3000, 6000, 12000]
const VEILED = new Set(['lost', 'reconnecting', 'failed', 'stalled'])
const STEADY_MS = 10000
const ESCAPE = '\x1b'
const PASTE_START = '\x1b[200~'
const LONGEST_TYPED_ESCAPE = 2

export const GRACE_MS = 20000
export const UNSENT_WINDOW_MS = 30000

export function retriesAlone(status) {
  return status?.state === 'busy' || (status?.state === 'error' && RETRIED_ALONE.has(status.error?.code))
}

export function mayPass(code) {
  return RETRIED_ALONE.has(code)
}

export function retryDelay(failures) {
  return MACHINE_RETRY_DELAYS_MS[Math.min(failures, MACHINE_RETRY_DELAYS_MS.length) - 1]
}

export function inGrace(status) {
  return mayPass(status?.error?.code) && !status.settled
}

export function isReturning(status, sessions) {
  return inGrace(status) && sessions.length > 0
}

export function isOffline(status, sessions) {
  return Boolean(status?.settled) && mayPass(status.error?.code) && sessions.length > 0
}

export function afterExit({ lost, failure, stopped, attempts, reachable = false }) {
  if (stopped || attempts >= PANE_RETRY_DELAYS_MS.length) {
    return { state: 'failed', retryIn: null }
  }
  const atOnce = lost && reachable && attempts === 0
  return { state: lost || failure ? 'lost' : 'ended', retryIn: atOnce ? 0 : PANE_RETRY_DELAYS_MS[attempts] }
}

export function afterAsked({ taken, status, tab }) {
  if (taken) {
    return null
  }
  if (status?.state !== 'error') {
    return { attach: true }
  }
  return { cause: status.error.code, ...afterExit({ lost: false, failure: status.error, stopped: stopsTab(status.error, tab), attempts: 0 }) }
}

export function afterReturn({ veiled, taken, status, tab }) {
  if (!veiled || taken) {
    return null
  }
  const refused = status?.state === 'error' && !mayPass(status.error?.code)
  if (!refused && !stopsTab(status?.needs, tab)) {
    return { attach: true }
  }
  return { state: 'failed', cause: refused ? status.error.code : status.needs.code }
}

export function afterStall(cameBack) {
  return { state: 'stalled', cause: 'timeout', attach: cameBack }
}

export function within(pending, tooLate = () => {}, ms = GRACE_MS) {
  let timer = null
  const limit = new Promise((resolve, reject) => {
    timer = setTimeout(() => {
      reject({ code: 'timeout', message: '', stalled: true })
      pending.then(tooLate).catch((err) => console.error(err))
    }, ms)
  })
  return Promise.race([pending, limit]).finally(() => clearTimeout(timer))
}

export function boundWait(tooLong, ms = GRACE_MS) {
  let timer = null
  return (waiting) => {
    clearTimeout(timer)
    timer = waiting ? setTimeout(tooLong, ms) : null
  }
}

export function openingState(state) {
  return VEILED.has(state) ? 'reconnecting' : 'connecting'
}

export function exitCause({ lost, failure }) {
  if (failure) {
    return normalizeError(failure).code
  }
  return lost ? 'link_lost' : ''
}

function veilMessage(cause, machineCode) {
  if (asksForPassword(machineCode)) {
    return `errors.${machineCode}`
  }
  if (!cause) {
    return 'terminal.ended'
  }
  if (cause === 'link_lost' && machineCode === 'timeout') {
    return 'errors.timeout'
  }
  return `errors.${cause}`
}

function staysCalm(state, cause, status) {
  if (state === 'stalled' || (cause && !mayPass(cause))) {
    return false
  }
  return state === 'failed' ? inGrace(status) : !status?.settled
}

export function veilOf(state, cause, status, asked = false) {
  if (!VEILED.has(state)) {
    return null
  }
  const password = asksForPassword(status?.error?.code)
  return {
    message: veilMessage(cause, status?.error?.code),
    calm: asked || (!password && staysCalm(state, cause, status)),
    retrying: state === 'reconnecting',
    immediate: asked,
    ...(password && { password })
  }
}

export function reattaches(state, machineBefore, machineNow) {
  return machineNow === 'ok' && machineBefore !== 'ok' && ['lost', 'failed', 'stalled'].includes(state)
}

export function reattachPlan() {
  return { retryIn: 0, attempts: 1 }
}

export function isTyped(text) {
  return !text.startsWith(ESCAPE) || text.startsWith(PASTE_START) || text.length <= LONGEST_TYPED_ESCAPE
}

export function mayBeUnsent({ wroteAt, heardAt, droppedAt, leftAt = 0, now }) {
  const until = leftAt > wroteAt ? leftAt : now
  return Boolean(droppedAt) || (wroteAt > heardAt && until - wroteAt <= UNSENT_WINDOW_MS)
}

export function attemptsAfter(attempts, attachedForMs) {
  return attachedForMs >= STEADY_MS ? 0 : attempts
}

export function stillAttached(through, current) {
  return Boolean(through) && through === current
}
