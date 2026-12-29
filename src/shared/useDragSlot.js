import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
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

export function useDragSlot({ list, slot, axis = 'x', ids, onDrop, onSettle }) {
  const along = AXES[axis]
  const lifted = ref('')
  const gliding = ref(false)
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

  function start(event, id) {
    swallowClick = false
    if (press || !event.isPrimary || event.button !== 0 || event.target.closest('[data-drag-block]')) {
      return
    }
    const touch = event.pointerType !== 'mouse'
    press = {
      id,
      touch,
      pointerId: event.pointerId,
      element: event.currentTarget,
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
    if (event.pointerId !== press.pointerId || gliding.value) {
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
    const scroller = list.value
    const items = [...(scroller?.querySelectorAll(':scope > [data-drag-id]') || [])]
    const from = items.indexOf(element)
    if (from < 0 || items.length < 2) {
      end()
      return
    }
    const view = scroller.getBoundingClientRect()
    const boxes = items.map((item) => {
      const box = item.getBoundingClientRect()
      return { start: box[along.start] - view[along.start] + scroller[along.scroll], size: box[along.size] }
    })
    Object.assign(press, {
      items,
      boxes,
      from,
      to: from,
      view: { start: view[along.start], end: view[along.end] },
      origin: press.touch ? press.last : press[axis],
      scrolled: scroller[along.scroll]
    })
    element.setPointerCapture(press.pointerId)
    lifted.value = press.id
    slot.value.style[along.size] = `${boxes[from].size}px`
    slot.value.style.transform = translate(boxes[from].start)
  }

  function schedule() {
    if (!frame && press?.items) {
      frame = requestAnimationFrame(follow)
    }
  }

  function autoScroll(time) {
    const scroller = list.value
    const speed = edgeSpeed(press.last, press.view.start, press.view.end, EDGE_PX, EDGE_SPEED_PX_S)
    const limit = scroller[along.extent] - scroller[along.view]
    const position = scroller[along.scroll]
    if (!speed || (speed < 0 && position <= 0) || (speed > 0 && position >= limit - 1)) {
      press.time = 0
      press.carry = 0
      return false
    }
    const elapsed = press.time ? Math.min(time - press.time, FRAME_CAP_MS) : FIRST_FRAME_MS
    press.time = time
    press.carry += (speed * elapsed) / 1000
    const whole = Math.trunc(press.carry)
    press.carry -= whole
    scroller[along.scroll] += whole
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
    const { boxes, from, items } = press
    const offset = clampOffset(boxes, from, press.last - press.origin + list.value[along.scroll] - press.scrolled)
    items[from].style.transform = translate(offset)
    const to = targetIndex(boxes, from, offset)
    if (to === press.to) {
      return
    }
    press.to = to
    items.forEach((item, index) => {
      if (index !== from) {
        item.style.transform = translate(shiftOf(boxes, from, to, index))
      }
    })
    slot.value.style.transform = translate(slotStart(boxes, from, to))
  }

  function release(event) {
    if (event.pointerId !== press.pointerId || gliding.value) {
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
    const { boxes, from, items } = press
    cancelAnimationFrame(frame)
    frame = 0
    press.to = to
    gliding.value = true
    items.forEach((item, index) => {
      if (index !== from) {
        item.style.transform = translate(shiftOf(boxes, from, to, index))
      }
    })
    const element = items[from]
    const home = translate(slotStart(boxes, from, to) - boxes[from].start)
    slot.value.style.transform = translate(slotStart(boxes, from, to))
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
    const { from, to, items, focused } = press
    const order = movedTo(
      items.map((item) => item.dataset.dragId),
      from,
      to
    )
    end()
    onSettle?.(focused)
    if (to !== from) {
      onDrop(order)
    }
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
    press.items?.forEach((item) => {
      item.removeEventListener('transitionend', landed)
      item.style.transform = ''
    })
    press = null
    lifted.value = ''
    gliding.value = false
  }

  function cancel() {
    if (gliding.value) {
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
    list.value.addEventListener('touchmove', holdScroll, { passive: false })
    list.value.addEventListener('contextmenu', holdMenu)
  })

  onBeforeUnmount(() => {
    list.value?.removeEventListener('touchmove', holdScroll)
    list.value?.removeEventListener('contextmenu', holdMenu)
    end()
  })

  return { lifted, gliding, start, filterClick }
}
