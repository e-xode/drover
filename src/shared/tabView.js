export const WHOLE_TAB = 0.99
export const MOSTLY_TAB = 0.5

export function edgesOf(ids, shareOf) {
  return {
    left: ids.length > 0 && shareOf(ids[0]) < WHOLE_TAB,
    right: ids.length > 0 && shareOf(ids[ids.length - 1]) < WHOLE_TAB
  }
}

export function hiddenWaits(ids, shareOf, waits) {
  return ids.some((id) => shareOf(id) < MOSTLY_TAB && waits(id))
}
