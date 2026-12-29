import { SPOT_SIZE_PX } from '../panes/promptSpot'

const SENDING_KINDS = ['claude', 'opencode']

export function offersSend(kind) {
  return SENDING_KINDS.includes(kind)
}

export function keepsControl({ listening, asks, lingering, covered }) {
  return listening || (!covered && (!asks || Boolean(lingering)))
}

export function controlPlace({ spot, last, recording }) {
  if (spot) {
    return spot
  }
  if (!recording) {
    return null
  }
  return last ? { ...last, adrift: true } : { corner: true }
}

function pixels(value) {
  return `${value}px`
}

export function patchStyle({ width, height, right = (SPOT_SIZE_PX - width) / 2 }) {
  return { width: pixels(width), height: pixels(height), right: pixels(right) }
}

function inside(value, slots = 1) {
  return `min(${value}px, calc(100% - ${slots * SPOT_SIZE_PX}px))`
}

export function controlStyle(place, slots = 1) {
  if (place.corner) {
    return {}
  }
  const written = place.adrift ? inside : pixels
  return { top: written(place.top), right: written(place.right, slots) }
}
