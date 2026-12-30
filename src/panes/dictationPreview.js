import { spaced } from '../shared/prompt'
import { placeComposition } from './composition'
import { inputCursor } from './promptWatcher'

export const REDRAW_PAUSE_MS = 100

export function createDictationPreview(terminal, { screen }) {
  const helpers = terminal.element.querySelector('.xterm-helpers')
  const area = terminal.element.querySelector('.xterm-screen')
  let view = null
  let rendered = null
  let pause = null
  let stale = false
  let text = ''
  let placed = ''

  function set(name, value) {
    view.style.setProperty(`--preview-${name}`, `${value}px`)
  }

  function withdraw() {
    view?.remove()
    placed = ''
  }

  function create() {
    view = terminal.element.ownerDocument.createElement('div')
    view.className = 'dictation-preview'
    view.setAttribute('aria-hidden', 'true')
  }

  function textBefore({ row, column }) {
    const buffer = terminal.buffer.active
    return buffer.getLine(buffer.viewportY + row)?.getCell(column - 1)?.getChars() || ''
  }

  function show(spot, width, height) {
    const cell = { width: width / terminal.cols, height: height / terminal.rows }
    const shown = spaced(text, textBefore(spot))
    const key = [shown, spot.row, spot.column, width, height].join('|')
    if (key === placed) {
      return
    }
    placed = key
    if (!view) {
      create()
    }
    view.textContent = shown
    view.style.fontFamily = terminal.options.fontFamily
    view.style.fontSize = `${terminal.options.fontSize}px`
    set('width', width)
    set('room', height)
    set('row', cell.height)
    helpers.appendChild(view)
    const heightWith = (indent) => {
      set('indent', indent)
      return Math.min(view.scrollHeight, height)
    }
    const fitted = placeComposition({ left: spot.column * cell.width, top: spot.row * cell.height, screenHeight: height }, heightWith)
    set('indent', fitted.indent)
    set('top', fitted.top)
    view.scrollTop = view.scrollHeight
  }

  function draw() {
    const context = screen()
    const spot = context && inputCursor(terminal, context)
    const width = area.clientWidth
    const height = area.clientHeight
    if (spot && width && height) {
      show(spot, width, height)
    } else {
      withdraw()
    }
  }

  function paused() {
    pause = null
    if (stale) {
      redraw()
    }
  }

  function redraw() {
    if (pause !== null) {
      stale = true
      return
    }
    stale = false
    draw()
    pause = setTimeout(paused, REDRAW_PAUSE_MS)
  }

  function followRender() {
    const buffer = terminal.buffer.active
    if (buffer.viewportY !== buffer.baseY) {
      withdraw()
    } else {
      redraw()
    }
  }

  function clear() {
    text = ''
    stale = false
    clearTimeout(pause)
    pause = null
    rendered?.dispose()
    rendered = null
    withdraw()
  }

  return {
    show(next) {
      if (!next) {
        clear()
      } else if (next !== text) {
        text = next
        rendered ||= terminal.onRender(followRender)
        redraw()
      }
    },
    refresh() {
      if (text) {
        redraw()
      }
    },
    dispose: clear
  }
}
