import { clampWidth, clearColumnWidth, COLUMN_DEFAULT, COLUMN_MIN, columnDragging, widestColumn, writeColumnWidth } from './columnWidth'

const THRESHOLD = 3
const KEY_STEP = 8

const KEY_TARGETS = {
  ArrowLeft: (width) => width - KEY_STEP,
  ArrowRight: (width) => width + KEY_STEP,
  Home: () => COLUMN_MIN,
  End: (width, widest) => widest
}

export function createColumnResize({ column, storage, settled, schedule = (job) => requestAnimationFrame(job), unschedule = (frame) => cancelAnimationFrame(frame) }) {
  let press = null
  let frame = null

  const shown = () => Math.round(column().getBoundingClientRect().width)
  const widest = () => widestColumn(column().parentElement.clientWidth)
  const apply = (width) => (column().style.width = `${width}px`)

  function dropFrame() {
    if (frame !== null) {
      unschedule(frame)
      frame = null
    }
  }

  function end() {
    const ended = press
    press = null
    dropFrame()
    return ended
  }

  function finish() {
    columnDragging.value = false
    settled()
  }

  function reset() {
    end()
    clearColumnWidth(storage)
    apply(COLUMN_DEFAULT)
    finish()
  }

  function cancel() {
    const ended = end()
    if (ended?.moved) {
      columnDragging.value = false
      const element = column()
      if (element) {
        element.style.width = ended.style
      }
      settled()
    }
  }

  return {
    pressed: () => Boolean(press),
    cancel,
    reset,
    down({ clientX }) {
      press = { x: clientX, from: shown(), widest: widest(), style: column().style.width, width: 0, moved: false }
    },
    move({ clientX }) {
      if (!press) {
        return
      }
      const offset = clientX - press.x
      if (!press.moved && Math.abs(offset) < THRESHOLD) {
        return
      }
      press.moved = true
      press.width = clampWidth(press.from + offset, press.widest)
      columnDragging.value = true
      frame ??= schedule(() => {
        frame = null
        apply(press.width)
      })
    },
    up() {
      const ended = end()
      if (!ended?.moved) {
        return
      }
      if (ended.width === ended.from) {
        column().style.width = ended.style
      } else {
        apply(ended.width)
        writeColumnWidth(ended.width, storage)
      }
      finish()
    },
    key(event) {
      const { key, altKey, ctrlKey, metaKey, shiftKey } = event
      if (altKey || ctrlKey || metaKey || shiftKey) {
        return
      }
      if (press) {
        if (key === 'Escape') {
          if (press.moved) {
            event.preventDefault()
            event.stopPropagation()
          }
          cancel()
        }
        return
      }
      if (key === 'Enter') {
        event.preventDefault()
        reset()
        return
      }
      const target = KEY_TARGETS[key]
      if (!target) {
        return
      }
      event.preventDefault()
      const from = shown()
      const most = widest()
      const width = clampWidth(target(from, most), most)
      if (width !== from) {
        apply(width)
        writeColumnWidth(width, storage)
        settled()
      }
    }
  }
}
