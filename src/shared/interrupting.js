import { defaultStorage } from './storage'

const KEY = 'drover.interrupting'
const RESULTS = ['passed', 'failed']

export const NO_INTERRUPTING = Object.freeze({ on: false, checks: Object.freeze({}) })
export const NO_OUTPUT = Object.freeze({ kind: 'unknown', cancels: false, name: '' })

export function checkKey(voice, output) {
  return `${voice}|${output.kind}|${output.name}`
}

export function readingWay({ on, checks }, voice, output) {
  if (!on || output.kind === 'unknown') {
    return ''
  }
  if (output.kind === 'speakers' && (!output.cancels || checks[checkKey(voice, output)] !== 'passed')) {
    return 'unchecked'
  }
  return 'watch'
}

export function readInterrupting(storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return NO_INTERRUPTING
  }
  try {
    const kept = JSON.parse(store.getItem(KEY) ?? '{}')
    const checks = Object.entries(kept?.checks ?? {}).filter(([, result]) => RESULTS.includes(result))
    return { on: kept?.on === true, checks: Object.fromEntries(checks) }
  } catch (err) {
    console.error(err)
    return NO_INTERRUPTING
  }
}

export function writeInterrupting(settings, storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return
  }
  try {
    store.setItem(KEY, JSON.stringify(settings))
  } catch (err) {
    console.error(err)
  }
}
