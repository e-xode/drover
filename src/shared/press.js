function over(element, { clientX, clientY }) {
  const { left, right, top, bottom } = element.getBoundingClientRect()
  return clientX >= left && clientX <= right && clientY >= top && clientY <= bottom
}

export const HOLD_MS = 2000
export const SLOP_PX = 8

const MOUSE = 'mouse'
const MAIN_BUTTON = 0

const pointOf = ({ clientX, clientY }) => ({ clientX, clientY })

export function createPress({ act, held = () => {}, released = () => {}, hold = null, holdable = () => true, view = () => window, slop = Infinity }) {
  let finger = null
  let from = null
  let last = null
  let unhook = null
  let timer = null
  let spent = false
  let dead = false

  const lifted = (event) => Array.from(event.changedTouches).find((touch) => touch.identifier === finger)

  function end() {
    clearTimeout(timer)
    finger = null
    unhook?.()
    unhook = null
    if (!spent) {
      released()
    }
    spent = false
  }

  function ripen(target) {
    if (dead || target.disabled || !over(target, last) || !holdable()) {
      return
    }
    spent = true
    hold()
    released()
  }

  function begin(source, target, point) {
    finger = source
    dead = Boolean(target.disabled)
    last = pointOf(point)
    held()
    if (hold) {
      timer = setTimeout(() => ripen(target), HOLD_MS)
    }
  }

  function lift(target, point) {
    if (!spent && !dead && !target.disabled && over(target, point)) {
      act()
    }
    end()
  }

  return {
    touchstart(event) {
      event.preventDefault()
      if (finger === null) {
        const [touch] = event.changedTouches
        from = { x: touch.clientX, y: touch.clientY }
        begin(touch.identifier, event.currentTarget, touch)
      }
    },
    touchmove(event) {
      const touch = lifted(event)
      if (!touch) {
        return
      }
      last = pointOf(touch)
      if (Math.hypot(touch.clientX - from.x, touch.clientY - from.y) > slop) {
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
      const move = (moved) => (last = pointOf(moved))
      screen.addEventListener('mouseup', up)
      if (hold) {
        screen.addEventListener('mousemove', move)
      }
      unhook = () => {
        screen.removeEventListener('mouseup', up)
        screen.removeEventListener('mousemove', move)
      }
      begin(MOUSE, target, event)
    },
    click(event) {
      if (!event?.detail) {
        act()
      }
    }
  }
}
