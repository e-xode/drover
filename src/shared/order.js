export function moved(ids, id, targetId, after) {
  if (id === targetId || !ids.includes(id) || !ids.includes(targetId)) {
    return null
  }
  const next = ids.filter((item) => item !== id)
  next.splice(next.indexOf(targetId) + (after ? 1 : 0), 0, id)
  return next.some((item, index) => item !== ids[index]) ? next : null
}

export function inOrder(items, ids, key) {
  function position(item) {
    const found = ids.indexOf(item[key])
    return found === -1 ? ids.length : found
  }
  return [...items].sort((a, b) => position(a) - position(b))
}
