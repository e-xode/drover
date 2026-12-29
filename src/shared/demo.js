const KEY = 'drover.demo'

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
