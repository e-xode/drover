import { within } from './within'

const KEY = 'drover.demo'
const LEAVE_BOUND_MS = 1000

function readDemo() {
  try {
    return JSON.parse(globalThis.sessionStorage?.getItem(KEY) ?? 'null')
  } catch (err) {
    console.error(err)
    return null
  }
}

export const demo = readDemo()

export function enterDemo(settings) {
  try {
    globalThis.sessionStorage.setItem(KEY, JSON.stringify(settings))
  } catch (err) {
    console.error(err)
    return
  }
  globalThis.location.reload()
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
  if (backend.dictates()) {
    try {
      await within(backend.dictationCancel(), LEAVE_BOUND_MS)
    } catch (err) {
      console.error(err)
    }
  }
  leaveDemo()
}
