const RETRIED_ALONE = new Set(['timeout', 'unreachable', 'ssh', 'link_lost'])
const MACHINE_RETRY_DELAYS_MS = [5000, 10000, 20000, 40000, 60000]
const PANE_RETRY_DELAYS_MS = [1500, 3000, 6000, 12000]
const VEILED = new Set(['lost', 'reconnecting', 'failed'])

export function retriesAlone(status) {
  return status?.state === 'busy' || (status?.state === 'error' && RETRIED_ALONE.has(status.error?.code))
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

export function openingState(state) {
  return VEILED.has(state) ? 'reconnecting' : 'connecting'
}

export function veilOf(state, codes) {
  if (!VEILED.has(state)) {
    return null
  }
  return { message: codes.includes('timeout') ? 'errors.timeout' : 'errors.link_lost', retrying: state === 'reconnecting' }
}

export function reattaches(state, machineBefore, machineNow) {
  return machineNow === 'ok' && machineBefore !== 'ok' && (state === 'lost' || state === 'failed')
}
