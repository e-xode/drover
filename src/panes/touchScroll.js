const SLOP_PX = 8
const ROWS_PER_REPORT = 3
const CARRY_MS = 600
const SAMPLE_MS = 100
const FLING_PX_PER_MS = 0.3
const REST_PX_PER_MS = 0.05
const FRAME_CAP_MS = 100
const DECAY_MS = 325
const LINE_DELTA = 1

export function rowsPerReport(tab) {
  return tab.engine && tab.kind === 'claude' ? 1 : ROWS_PER_REPORT
}

export function createTouchScroll(
  terminal,
  {
    rowsForReport = () => ROWS_PER_REPORT,
    requestFrame = (step) => requestAnimationFrame(step),
    cancelFrame = (id) => cancelAnimationFrame(id),
    now = () => performance.now()
  } = {}
) {
  const element = terminal.element
  const screen = element.querySelector('.xterm-screen')
  let touch = null
  let frame = null
  let dragged = false
  let rest = 0
  let reported = 0
  let perReport = ROWS_PER_REPORT
  let heading = 0
  let movedAt = 0
  let rowHeight = 0
  let point = { clientX: 0, clientY: 0 }

  const reports = () => terminal.modes.mouseTrackingMode !== 'none'
  const arrows = () => !reports() && terminal.buffer.active.type === 'alternate'

  function wheel(count) {
    for (let turn = 0; turn < Math.abs(count); turn += 1) {
      element.dispatchEvent(new WheelEvent('wheel', { ...point, deltaMode: LINE_DELTA, deltaY: Math.sign(count), bubbles: true, cancelable: true }))
    }
  }

  function turn(rows) {
    if (reports()) {
      reported += rows
      const count = Math.trunc(reported / perReport)
      reported -= count * perReport
      wheel(count)
      return true
    }
    if (arrows()) {
      wheel(rows)
      return true
    }
    const before = terminal.buffer.active.viewportY
    terminal.scrollLines(rows)
    return terminal.buffer.active.viewportY !== before
  }

  function carry(distance) {
    if (Math.sign(distance) !== heading || now() - movedAt > CARRY_MS) {
      rest = 0
      reported = 0
    }
  }

  function travel(distance) {
    heading = Math.sign(distance) || heading
    movedAt = now()
    const total = rest + distance
    const rows = Math.trunc(total / rowHeight)
    rest = total - rows * rowHeight
    return rows === 0 || turn(rows)
  }

  function stop() {
    if (frame !== null) {
      cancelFrame(frame)
      frame = null
    }
  }

  function fling(speed) {
    let velocity = speed
    let last = now()
    function step() {
      frame = null
      const time = now()
      const elapsed = Math.min(time - last, FRAME_CAP_MS)
      last = time
      const moved = !arrows() && travel(velocity * elapsed)
      velocity *= Math.exp(-elapsed / DECAY_MS)
      if (moved && Math.abs(velocity) >= REST_PX_PER_MS) {
        frame = requestFrame(step)
      }
    }
    frame = requestFrame(step)
  }

  function speed(samples) {
    const time = now()
    const recent = samples.filter((sample) => time - sample.time <= SAMPLE_MS)
    const first = recent[0]
    const last = recent.at(-1)
    return recent.length > 1 && last.time > first.time ? (first.y - last.y) / (last.time - first.time) : 0
  }

  function started(event) {
    const caught = frame !== null
    stop()
    if (event.touches.length !== 1) {
      touch = null
      return
    }
    const { identifier, clientY } = event.touches[0]
    dragged = caught
    perReport = rowsForReport()
    rowHeight = screen.getBoundingClientRect().height / terminal.rows
    touch = { identifier, startY: clientY, lastY: clientY, dragging: false, samples: [{ time: now(), y: clientY }] }
  }

  function moved(event) {
    if (!touch || event.touches.length !== 1 || event.touches[0].identifier !== touch.identifier || !rowHeight) {
      return
    }
    const { clientX, clientY } = event.touches[0]
    if (!touch.dragging) {
      if (Math.abs(clientY - touch.startY) < SLOP_PX) {
        return
      }
      carry(touch.lastY - clientY)
    }
    touch.dragging = true
    dragged = true
    point = { clientX, clientY }
    const time = now()
    touch.samples = [...touch.samples.filter((sample) => time - sample.time <= SAMPLE_MS), { time, y: clientY }]
    const distance = touch.lastY - clientY
    touch.lastY = clientY
    travel(distance)
  }

  function ended() {
    const lifted = touch
    touch = null
    if (!lifted?.dragging || arrows()) {
      return
    }
    const velocity = speed(lifted.samples)
    if (Math.abs(velocity) > FLING_PX_PER_MS) {
      fling(velocity)
    }
  }

  function cancelled() {
    touch = null
  }

  const listeners = { touchstart: started, touchmove: moved, touchend: ended, touchcancel: cancelled }
  for (const [type, listener] of Object.entries(listeners)) {
    element.addEventListener(type, listener, { passive: true })
  }

  return {
    stop() {
      touch = null
      heading = 0
      stop()
    },
    isDrag: () => dragged,
    consumeDrag() {
      const was = dragged
      dragged = false
      return was
    },
    dispose() {
      touch = null
      stop()
      for (const [type, listener] of Object.entries(listeners)) {
        element.removeEventListener(type, listener)
      }
    }
  }
}
