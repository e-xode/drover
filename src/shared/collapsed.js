const KEY = 'drover.collapsed'

export function readCollapsed(storage) {
  const store = storage ?? globalThis.localStorage
  if (!store) {
    return []
  }
  try {
    const ids = JSON.parse(store.getItem(KEY) ?? '[]')
    return Array.isArray(ids) ? ids.filter((id) => typeof id === 'string') : []
  } catch (err) {
    console.error(err)
    return []
  }
}

export function writeCollapsed(ids, storage) {
  try {
    ;(storage ?? globalThis.localStorage).setItem(KEY, JSON.stringify(ids))
  } catch (err) {
    console.error(err)
  }
}
