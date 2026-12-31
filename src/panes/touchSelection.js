import { snapped, withoutBorders, wordAt } from './selectedText'

const SLOP_PX = 8

function clamp(value, least, most) {
  return Math.min(Math.max(value, least), most)
}

export function createTouchSelection(terminal, { surface, frame, output, changed, pressed }) {
  const screen = terminal.element.querySelector('.xterm-screen')
  let open = null
  let grip = null
  let touch = null
  let watching = []

  const ranged = () => open?.first !== undefined
  const scrolls = () => terminal.buffer.active.type === 'normal' && terminal.modes.mouseTrackingMode === 'none'

  function measure() {
    const box = screen.getBoundingClientRect()
    const outer = frame.getBoundingClientRect()
    return {
      box,
      outer,
      width: box.width / terminal.cols,
      height: box.height / terminal.rows,
      left: box.left - outer.left,
      top: box.top - outer.top
    }
  }

  function cellAt(x, y) {
    const { box, width, height } = measure()
    const column = clamp(Math.floor((x - box.left) / width), 0, terminal.cols - 1)
    const row = clamp(Math.floor((y - box.top) / height), 0, terminal.rows - 1)
    return (terminal.buffer.active.viewportY + row) * terminal.cols + column
  }

  function placeOf(index, along) {
    const { width, height, left, top } = measure()
    const row = Math.floor(index / terminal.cols) - terminal.buffer.active.viewportY
    return { row, x: left + ((index % terminal.cols) + along) * width, y: top + (row + 1) * height }
  }

  function draw() {
    const { box, outer, height, top } = measure()
    const start = placeOf(open.first, 0)
    const end = placeOf(open.last, 1)
    const onScreen = ({ row, x, y }) => (row >= 0 && row < terminal.rows ? { x, y } : null)
    const within = (y) => clamp(y, top, top + box.height)
    changed({
      pasteOnly: false,
      start: onScreen(start),
      end: onScreen(end),
      top: within(start.y - height),
      bottom: within(end.y),
      center: start.row === end.row ? (start.x + end.x) / 2 : outer.width / 2,
      width: outer.width,
      height: outer.height
    })
  }

  function select() {
    terminal.select(open.first % terminal.cols, Math.floor(open.first / terminal.cols), open.last - open.first + 1)
    draw()
  }

  function offerPaste(index, x) {
    open = {}
    output.release()
    terminal.clearSelection()
    const { outer, height } = measure()
    const { y } = placeOf(index, 0)
    changed({ pasteOnly: true, start: null, end: null, top: y - height, bottom: y, center: x - outer.left, width: outer.width, height: outer.height })
  }

  function read(index, x) {
    const word = wordAt(terminal.buffer.active, terminal.cols, index)
    if (!word) {
      offerPaste(index, x)
      return
    }
    open = { ...word }
    if (touch?.pressed) {
      touch.word = word
    }
    select()
  }

  function stretch(anchor, x, y) {
    if (scrolls()) {
      const { box } = measure()
      if (y < box.top) {
        terminal.scrollLines(-1)
      } else if (y > box.bottom) {
        terminal.scrollLines(1)
      }
    }
    const index = cellAt(x, y)
    Object.assign(open, snapped(terminal.buffer.active, terminal.cols, Math.min(anchor.first, index), Math.max(anchor.last, index)))
    select()
  }

  function end() {
    if (!open) {
      return
    }
    open = null
    grip = null
    if (touch) {
      touch.word = null
    }
    watching.forEach((listener) => listener.dispose())
    watching = []
    output.release()
    terminal.clearSelection()
    changed(null)
  }

  function watch() {
    if (watching.length) {
      return
    }
    watching = [
      terminal.onRender(() => {
        if (ranged()) {
          draw()
        }
      }),
      terminal.onSelectionChange(() => {
        if (ranged() && !terminal.hasSelection()) {
          end()
        }
      }),
      terminal.onResize(end)
    ]
  }

  function press(x, y) {
    const index = cellAt(x, y)
    const asked = {}
    open = asked
    output.hold()
    watch()
    terminal.write('', () => {
      if (open === asked) {
        read(index, x)
      }
    })
  }

  function menu(event) {
    if (event.pointerType !== 'touch') {
      return
    }
    event.preventDefault()
    event.stopPropagation()
    if (touch) {
      touch.pressed = true
      touch.dismisses = false
    }
    pressed()
    press(event.clientX, event.clientY)
  }

  function started(event) {
    if (event.touches.length !== 1) {
      touch = null
      return
    }
    const { identifier, clientX, clientY } = event.touches[0]
    touch = { identifier, x: clientX, y: clientY, dismisses: Boolean(open), moved: false, pressed: false, word: null }
    if (open && (!ranged() || !scrolls())) {
      end()
    }
  }

  function moved(event) {
    const finger = touch && Array.from(event.touches).find((item) => item.identifier === touch.identifier)
    if (!finger) {
      return
    }
    touch.moved ||= Math.hypot(finger.clientX - touch.x, finger.clientY - touch.y) >= SLOP_PX
    if (touch.moved && touch.word && ranged()) {
      stretch(touch.word, finger.clientX, finger.clientY)
    }
  }

  function ended(event) {
    const lifted = touch
    touch = null
    if (!lifted || lifted.moved) {
      return
    }
    if (lifted.dismisses || lifted.pressed) {
      event.preventDefault()
    }
    if (lifted.dismisses) {
      end()
    }
  }

  function cancelled() {
    touch = null
  }

  const listeners = [
    ['contextmenu', menu, { capture: true }],
    ['touchstart', started, { passive: true }],
    ['touchmove', moved, { passive: true }],
    ['touchend', ended, { passive: false }],
    ['touchcancel', cancelled, { passive: true }]
  ]
  listeners.forEach(([type, listener, options]) => surface.addEventListener(type, listener, options))

  return {
    end,
    dismiss() {
      const was = Boolean(open)
      end()
      return was
    },
    isOpen: () => Boolean(open),
    text: () => withoutBorders(terminal.getSelection()),
    grab(side, x, y) {
      if (!ranged()) {
        return
      }
      const [taken, fixed] = side === 'start' ? [open.first, open.last] : [open.last, open.first]
      const { outer, height } = measure()
      const place = placeOf(taken, 0.5)
      grip = { anchor: { first: fixed, last: fixed }, dx: x - outer.left - place.x, dy: y - outer.top - (place.y - height / 2) }
    },
    drag(x, y) {
      if (grip && ranged()) {
        stretch(grip.anchor, x - grip.dx, y - grip.dy)
      }
    },
    drop() {
      grip = null
    },
    dispose() {
      end()
      listeners.forEach(([type, listener, options]) => surface.removeEventListener(type, listener, options))
    }
  }
}
