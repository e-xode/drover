import { SPOT_SIZE_PX } from '../panes/promptSpot'

export function keepsControl({ listening, asks, lingering, covered }) {
  return listening || (!covered && (!asks || Boolean(lingering)))
}

export function controlPlace({ held, spot, last, recording }) {
  if (held || spot) {
    return held || spot
  }
  if (!recording) {
    return null
  }
  return last ? { ...last, adrift: true } : { corner: true }
}

function pixels(value) {
  return `${value}px`
}

function inside(value) {
  return `min(${value}px, calc(100% - ${SPOT_SIZE_PX}px))`
}

export function controlStyle(place) {
  if (place.corner) {
    return {}
  }
  const written = place.adrift ? inside : pixels
  return { top: written(place.top), right: written(place.right) }
}
