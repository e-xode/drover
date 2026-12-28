const KEY = 'drover.keySkipped'
const SKIPPED = '1'

export function readKeySkipped(storage) {
  const store = storage ?? globalThis.localStorage
  if (!store) {
    return false
  }
  try {
    return store.getItem(KEY) === SKIPPED
  } catch (err) {
    console.error(err)
    return false
  }
}

export function writeKeySkipped(skipped, storage) {
  const store = storage ?? globalThis.localStorage
  if (!store) {
    return
  }
  try {
    if (skipped) {
      store.setItem(KEY, SKIPPED)
    } else {
      store.removeItem(KEY)
    }
  } catch (err) {
    console.error(err)
  }
}
