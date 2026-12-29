export function woven(all, part) {
  const queue = [...part]
  const held = new Set(part)
  return all.map((item) => (held.has(item) ? queue.shift() : item))
}

export function inOrder(items, ids, key) {
  function position(item) {
    const found = ids.indexOf(item[key])
    return found === -1 ? ids.length : found
  }
  return [...items].sort((a, b) => position(a) - position(b))
}
