function over(element, { clientX, clientY }) {
  const { left, right, top, bottom } = element.getBoundingClientRect()
  return clientX >= left && clientX <= right && clientY >= top && clientY <= bottom
}

export const HOLD_MS = 1000

export function createPress({ act, held = () => {}, released = () => {}, hold = null, ripe = () => {} }) {
  let finger = null
  let timer = null
  let matured = false

  const lifted = (event) => Array.from(event.changedTouches).find((touch) => touch.identifier === finger)

  function end() {
    clearTimeout(timer)
    matured = false
    ripe(false)
    finger = null
    released()
  }

  return {
    touchstart(event) {
      event.preventDefault()
      if (finger === null) {
        finger = event.changedTouches[0].identifier
        held()
        if (hold) {
          timer = setTimeout(() => {
            matured = true
            ripe(true)
          }, HOLD_MS)
        }
      }
    },
    touchend(event) {
      event.preventDefault()
      const touch = lifted(event)
      if (!touch) {
        return
      }
      const target = event.currentTarget
      if (!target.disabled && over(target, touch)) {
        if (matured) {
          hold()
        } else {
          act()
        }
      }
      end()
    },
    touchcancel(event) {
      if (lifted(event)) {
        end()
      }
    },
    click() {
      act()
    }
  }
}
