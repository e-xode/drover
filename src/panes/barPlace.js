const GAP_PX = 8

export function barPlace({ top, bottom, center, width, height }, { bar, handle }) {
  const above = top - GAP_PX - bar
  const below = bottom + handle + GAP_PX
  const fits = below + bar <= height ? below : 0
  return { y: above >= 0 ? above : fits, along: width ? Math.min(Math.max(center / width, 0), 1) : 0.5 }
}
