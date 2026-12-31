import { within } from './within'

const KEY = 'drover.demo'
const LEAVE_BOUND_MS = 1000
const CLOSE_BOUND_MS = 3000

function readDemo() {
  try {
    return JSON.parse(globalThis.sessionStorage?.getItem(KEY) ?? 'null')
  } catch (err) {
    console.error(err)
    return null
  }
}

export const demo = readDemo()

async function bounded(work, ms) {
  try {
    await within(work(), ms)
  } catch (err) {
    console.error(err)
  }
}

async function silence(backend) {
  await bounded(async () => {
    const { transcriber } = await backend.voiceGet()
    if (transcriber !== 'off') {
      await backend.dictationCancel()
    }
  }, LEAVE_BOUND_MS)
}

export async function enterDemo(backend, settings) {
  try {
    globalThis.sessionStorage.setItem(KEY, JSON.stringify(settings))
  } catch (err) {
    console.error(err)
    return false
  }
  await silence(backend)
  await bounded(() => backend.closeTerminals(), CLOSE_BOUND_MS)
  globalThis.location.reload()
  return true
}

export function abandonDemo(err) {
  console.error(err)
  if (demo) {
    leaveDemo()
  }
}

export function leaveDemo() {
  try {
    globalThis.sessionStorage.removeItem(KEY)
  } catch (err) {
    console.error(err)
    return
  }
  globalThis.location.reload()
}

export async function quitDemo(backend) {
  await silence(backend)
  leaveDemo()
}
