import { normalizeError } from './errors'

const RETRIED_ALONE = new Set(['timeout', 'unreachable', 'ssh', 'link_lost'])
const MACHINE_RETRY_DELAYS_MS = [5000, 10000, 20000, 40000, 60000]
const PANE_RETRY_DELAYS_MS = [1500, 3000, 6000, 12000]
const VEILED = new Set(['lost', 'reconnecting', 'failed'])
const STEADY_MS = 10000

export function retriesAlone(status) {
  return status?.state === 'busy' || (status?.state === 'error' && RETRIED_ALONE.has(status.error?.code))
}

export function mayPass(code) {
  return RETRIED_ALONE.has(code)
}

export function retryDelay(failures) {
  return MACHINE_RETRY_DELAYS_MS[Math.min(failures, MACHINE_RETRY_DELAYS_MS.length) - 1]
}

export function isOffline(status, sessions) {
  return RETRIED_ALONE.has(status?.error?.code) && sessions.length > 0
}

export function afterExit({ lost, failure, stopped, attempts }) {
  if (stopped || attempts >= PANE_RETRY_DELAYS_MS.length) {
    return { state: 'failed', retryIn: null }
  }
  return { state: lost || failure ? 'lost' : 'ended', retryIn: PANE_RETRY_DELAYS_MS[attempts] }
}

export function afterAsked(status, stopped) {
  if (status?.state !== 'error') {
    return null
  }
  return { cause: status.error.code, ...afterExit({ lost: false, failure: status.error, stopped, attempts: 0 }) }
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
  if (!cause) {
    return 'terminal.ended'
  }
  if (cause === 'link_lost' && machineCode === 'timeout') {
    return 'errors.timeout'
  }
  return `errors.${cause}`
}

export function veilOf(state, cause, machineCode) {
  if (!VEILED.has(state)) {
    return null
  }
  return { message: veilMessage(cause, machineCode), retrying: state === 'reconnecting' }
}

export function reattaches(state, machineBefore, machineNow) {
  return machineNow === 'ok' && machineBefore !== 'ok' && (state === 'lost' || state === 'failed')
}

export function reattachPlan() {
  return { retryIn: PANE_RETRY_DELAYS_MS[0], attempts: 1 }
}

export function attemptsAfter(attempts, attachedForMs) {
  return attachedForMs >= STEADY_MS ? 0 : attempts
}

export function stillAttached(through, current) {
  return Boolean(through) && through === current
}
