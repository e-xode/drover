import { onBeforeUnmount, onMounted, watch } from 'vue'
import { clampOffset, edgeSpeed, movedTo, shiftOf, slotStart, targetIndex } from './dragGeometry'

const MOUSE_SLOP_PX = 4
const TOUCH_SLOP_PX = 8
const HOLD_MS = 350
const EDGE_PX = 44
const EDGE_SPEED_PX_S = 720
const FRAME_CAP_MS = 50
const FIRST_FRAME_MS = 16
const GLIDE_GUARD_MS = 260

const AXES = {
  x: { point: 'clientX', start: 'left', end: 'right', size: 'width', scroll: 'scrollLeft', extent: 'scrollWidth', view: 'clientWidth', translate: 'translateX' },
  y: { point: 'clientY', start: 'top', end: 'bottom', size: 'height', scroll: 'scrollTop', extent: 'scrollHeight', view: 'clientHeight', translate: 'translateY' }
}

export function useDragSlot({ scroller, axis = 'x', ids, onDrop, onSettle, onHold }) {
  const along = AXES[axis]
  let press = null
  let frame = 0
  let swallowClick = false

  function listen(method) {
    window[method]('pointermove', move)
    window[method]('pointerup', release)
    window[method]('pointercancel', cancelPointer)
    window[method]('lostpointercapture', lost)
    window[method]('blur', cancel)
    window[method]('keydown', escape, true)
  }

  function translate(offset) {
    return offset ? `${along.translate}(${offset}px)` : ''
  }

  function forget() {
    swallowClick = false
  }

  function start(event) {
    forget()
    if (press || !event.isPrimary || event.button !== 0 || event.target.closest('[data-drag-block]')) {
      return
    }
    const touch = event.pointerType !== 'mouse'
    press = {
      touch,
      pointerId: event.pointerId,
      element: event.currentTarget.closest('[data-drag-id]'),
      x: event.clientX,
      y: event.clientY,
      last: event[along.point],
      focused: document.activeElement,
      hold: touch ? setTimeout(lift, HOLD_MS) : null,
      items: null,
      time: 0,
      carry: 0
    }
    listen('addEventListener')
  }

  function move(event) {
    if (event.pointerId !== press.pointerId || press.gliding) {
      return
    }
    press.last = event[along.point]
    if (!press.items) {
      const travelled = Math.hypot(event.clientX - press.x, event.clientY - press.y)
      if (press.touch) {
        if (travelled > TOUCH_SLOP_PX) {
          end()
        }
        return
      }
      if (travelled < MOUSE_SLOP_PX) {
        return
      }
      lift()
    }
    schedule()
  }

  function lift() {
    const { element } = press
    const area = scroller.value
    const container = element.parentElement
    const items = [...container.querySelectorAll(':scope > [data-drag-id]')]
    const slot = container.querySelector(':scope > [data-drag-slot]')
    const from = items.indexOf(element)
    if (!area || !slot || from < 0 || items.length < 2) {
      end()
      return
    }
    const before = element.getBoundingClientRect()[along.start]
    element.dataset.dragCarried = ''
    const view = area.getBoundingClientRect()
    const scrolled = area[along.scroll]
    const boxes = items.map((item) => {
      const box = item.getBoundingClientRect()
      return { start: box[along.start] - view[along.start] + scrolled, size: box[along.size] }
    })
    const base = container === area ? 0 : container.getBoundingClientRect()[along.start] - view[along.start] + scrolled
    const reflowed = boxes[from].start - scrolled + view[along.start] - before
    Object.assign(press, {
      area,
      container,
      slot,
      base,
      items,
      boxes,
      from,
      to: from,
      view: { start: view[along.start], end: view[along.end] },
      origin: (press.touch ? press.last : press[axis]) + reflowed,
      scrolled
    })
    element.dataset.dragLifted = ''
    area.dataset.dragging = ''
    element.setPointerCapture(press.pointerId)
    slot.dataset.dragShown = ''
    slot.style[along.size] = `${boxes[from].size}px`
    placeSlot(from)
    onHold?.(true)
  }

  function placeSlot(to) {
    const { boxes, from, base, slot } = press
    slot.style.transform = translate(slotStart(boxes, from, to) - base)
  }

  function openPlace(to) {
    const { boxes, from, items } = press
    items.forEach((item, index) => {
      if (index !== from) {
        item.style.transform = translate(shiftOf(boxes, from, to, index))
      }
    })
    placeSlot(to)
  }

  function schedule() {
    if (!frame && press?.items) {
      frame = requestAnimationFrame(follow)
    }
  }

  function scrollBounds() {
    const { area, boxes, from, view } = press
    const first = boxes[0]
    const last = boxes[boxes.length - 1]
    const room = boxes[from].size
    return {
      low: Math.max(0, first.start - room),
      high: Math.min(area[along.extent] - area[along.view], last.start + last.size + room - (view.end - view.start))
    }
  }

  function autoScroll(time) {
    const { area } = press
    const speed = edgeSpeed(press.last, press.view.start, press.view.end, EDGE_PX, EDGE_SPEED_PX_S)
    const position = area[along.scroll]
    const { low, high } = speed ? scrollBounds() : {}
    if (!speed || (speed < 0 && position <= low) || (speed > 0 && position >= high - 1)) {
      press.time = 0
      press.carry = 0
      return false
    }
    const elapsed = press.time ? Math.min(time - press.time, FRAME_CAP_MS) : FIRST_FRAME_MS
    press.time = time
    press.carry += (speed * elapsed) / 1000
    const whole = Math.trunc(press.carry)
    press.carry -= whole
    area[along.scroll] += whole
    return true
  }

  function follow(time) {
    frame = 0
    const scrolling = autoScroll(time)
    place()
    if (scrolling) {
      schedule()
    }
  }

  function place() {
    const { area, boxes, from, items } = press
    const offset = clampOffset(boxes, from, press.last - press.origin + area[along.scroll] - press.scrolled)
    items[from].style.transform = translate(offset)
    const to = targetIndex(boxes, from, offset)
    if (to === press.to) {
      return
    }
    press.to = to
    openPlace(to)
  }

  function release(event) {
    if (event.pointerId !== press.pointerId || press.gliding) {
      return
    }
    if (!press.items) {
      end()
      return
    }
    press.last = event[along.point]
    cancelAnimationFrame(frame)
    frame = 0
    place()
    swallowClick = true
    glide(press.to)
  }

  function glide(to) {
    const { boxes, from, items, area } = press
    cancelAnimationFrame(frame)
    frame = 0
    press.to = to
    press.gliding = true
    area.dataset.gliding = ''
    openPlace(to)
    const element = items[from]
    const home = translate(slotStart(boxes, from, to) - boxes[from].start)
    if (matchMedia('(prefers-reduced-motion: reduce)').matches || element.style.transform === home) {
      finish()
      return
    }
    element.addEventListener('transitionend', landed)
    press.guard = setTimeout(finish, GLIDE_GUARD_MS)
    frame = requestAnimationFrame(() => {
      element.style.transform = home
    })
  }

  function landed(event) {
    if (event.target === event.currentTarget && event.propertyName === 'transform') {
      finish()
    }
  }

  function finish() {
    if (!press?.items) {
      return
    }
    const { from, to, items, focused, container, element } = press
    const order = movedTo(
      items.map((item) => item.dataset.dragId),
      from,
      to
    )
    const id = element.dataset.dragId
    end()
    onSettle?.(focused)
    if (to !== from) {
      onDrop(order, container, id)
    }
  }

  function clearMarks() {
    const { element, area, slot, items } = press
    delete element.dataset.dragCarried
    delete element.dataset.dragLifted
    delete area.dataset.dragging
    delete area.dataset.gliding
    delete slot.dataset.dragShown
    items.forEach((item) => {
      item.removeEventListener('transitionend', landed)
      item.style.transform = ''
    })
  }

  function end() {
    if (!press) {
      return
    }
    listen('removeEventListener')
    clearTimeout(press.hold)
    clearTimeout(press.guard)
    cancelAnimationFrame(frame)
    frame = 0
    const lifted = Boolean(press.items)
    if (lifted) {
      clearMarks()
    }
    press = null
    if (lifted) {
      onHold?.(false)
    }
  }

  function cancel() {
    if (press?.gliding) {
      return
    }
    if (press?.items) {
      swallowClick = true
      glide(press.from)
    } else {
      end()
    }
  }

  function cancelPointer(event) {
    if (event.pointerId === press.pointerId) {
      cancel()
    }
  }

  function lost(event) {
    if (event.pointerId === press.pointerId && event.target === press.element) {
      cancel()
    }
  }

  function escape(event) {
    if (event.key === 'Escape' && press?.items) {
      event.preventDefault()
      event.stopPropagation()
      cancel()
    }
  }

  function holdScroll(event) {
    if (press?.items) {
      event.preventDefault()
    }
  }

  function holdMenu(event) {
    if (press?.touch) {
      event.preventDefault()
    }
  }

  function filterClick(event) {
    if (swallowClick && event.detail > 0) {
      event.preventDefault()
      event.stopPropagation()
    }
    swallowClick = false
  }

  watch(ids, end)

  onMounted(() => {
    scroller.value.addEventListener('touchmove', holdScroll, { passive: false })
    scroller.value.addEventListener('contextmenu', holdMenu)
  })

  onBeforeUnmount(() => {
    scroller.value?.removeEventListener('touchmove', holdScroll)
    scroller.value?.removeEventListener('contextmenu', holdMenu)
    end()
  })

  return { start, forget, filterClick }
}
