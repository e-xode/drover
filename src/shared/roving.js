const STEPS = { ArrowUp: -1, ArrowLeft: -1, ArrowDown: 1, ArrowRight: 1 }
const FLAT_KEYS = ['ArrowLeft', 'ArrowRight']

export function neighbour(names, current, key, { flat = false } = {}) {
  if (key === 'Home') {
    return names[0]
  }
  if (key === 'End') {
    return names[names.length - 1]
  }
  if (!(key in STEPS) || (flat && !FLAT_KEYS.includes(key))) {
    return null
  }
  return names[(names.indexOf(current) + STEPS[key] + names.length) % names.length]
}
