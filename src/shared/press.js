function over(element, { clientX, clientY }) {
  const { left, right, top, bottom } = element.getBoundingClientRect()
  return clientX >= left && clientX <= right && clientY >= top && clientY <= bottom
}

export function createPress({ act, held = () => {}, released = () => {} }) {
  let finger = null

  const lifted = (event) => Array.from(event.changedTouches).find((touch) => touch.identifier === finger)

  function end() {
    finger = null
    released()
  }

  return {
    touchstart(event) {
      event.preventDefault()
      if (finger === null) {
        finger = event.changedTouches[0].identifier
        held()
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
        act()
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
