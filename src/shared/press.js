function over(element, { clientX, clientY }) {
  const { left, right, top, bottom } = element.getBoundingClientRect()
  return clientX >= left && clientX <= right && clientY >= top && clientY <= bottom
}

export const HOLD_MS = 1000
export const SLOP_PX = 8

const MOUSE = 'mouse'
const MAIN_BUTTON = 0

export function createPress({ act, held = () => {}, released = () => {}, hold = null, ripe = () => {}, view = () => window, slop = Infinity }) {
  let finger = null
  let from = null
  let unhook = null
  let timer = null
  let matured = false

  const lifted = (event) => Array.from(event.changedTouches).find((touch) => touch.identifier === finger)

  function end() {
    clearTimeout(timer)
    matured = false
    ripe(false)
    finger = null
    unhook?.()
    unhook = null
    released()
  }

  function begin(source) {
    finger = source
    held()
    if (hold) {
      timer = setTimeout(() => {
        matured = true
        ripe(true)
      }, HOLD_MS)
    }
  }

  function lift(target, point) {
    if (!target.disabled && over(target, point)) {
      if (matured) {
        hold()
      } else {
        act()
      }
    }
    end()
  }

  return {
    touchstart(event) {
      event.preventDefault()
      if (finger === null) {
        const [touch] = event.changedTouches
        from = { x: touch.clientX, y: touch.clientY }
        begin(touch.identifier)
      }
    },
    touchmove(event) {
      const touch = lifted(event)
      if (touch && Math.hypot(touch.clientX - from.x, touch.clientY - from.y) > slop) {
        end()
      }
    },
    touchend(event) {
      event.preventDefault()
      const touch = lifted(event)
      if (touch) {
        lift(event.currentTarget, touch)
      }
    },
    touchcancel(event) {
      if (lifted(event)) {
        end()
      }
    },
    mousedown(event) {
      if (finger === MOUSE) {
        end()
      }
      if (event.button !== MAIN_BUTTON || finger !== null) {
        return
      }
      const target = event.currentTarget
      const screen = view()
      const up = (release) => {
        if (release.button === MAIN_BUTTON) {
          lift(target, release)
        }
      }
      screen.addEventListener('mouseup', up)
      unhook = () => screen.removeEventListener('mouseup', up)
      begin(MOUSE)
    },
    click(event) {
      if (!event?.detail) {
        act()
      }
    }
  }
}
