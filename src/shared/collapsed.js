const KEY = 'drover.collapsed'

export function readCollapsed(storage) {
  try {
    const ids = JSON.parse((storage ?? globalThis.localStorage).getItem(KEY) ?? '[]')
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
