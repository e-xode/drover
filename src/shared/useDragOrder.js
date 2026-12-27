import { onBeforeUnmount, ref } from 'vue'

const THRESHOLD_PX = 5

function itemAt(group, x, y) {
  let element = document.elementFromPoint(x, y)?.closest('[data-drag-group]')
  while (element && element.dataset.dragGroup !== group) {
    element = element.parentElement?.closest('[data-drag-group]')
  }
  return element || null
}

function targetAt(group, x, y) {
  const item = itemAt(group, x, y)
  if (!item) {
    return { targetId: null, after: false }
  }
  const box = item.getBoundingClientRect()
  return { targetId: item.dataset.dragId, after: y > box.top + box.height / 2 }
}

export function useDragOrder(onDrop) {
  const drag = ref(null)
  let pressed = null
  let saving = false
  let swallowClick = false

  function listen(method) {
    window[method]('pointermove', move)
    window[method]('pointerup', release)
    window[method]('pointercancel', cancel)
    window[method]('lostpointercapture', lost)
  }

  function finish() {
    listen('removeEventListener')
    pressed = null
    drag.value = null
  }

  function press(event, group, id) {
    if (saving || !event.isPrimary || event.button !== 0) {
      return
    }
    finish()
    if (event.pointerType !== 'mouse' && !event.target.closest('[data-drag-handle]')) {
      return
    }
    pressed = { group, id, x: event.clientX, y: event.clientY, pointerId: event.pointerId, element: event.currentTarget }
    listen('addEventListener')
  }

  function move(event) {
    if (event.pointerId !== pressed.pointerId) {
      return
    }
    if (!pressed.element.isConnected) {
      finish()
      return
    }
    if (!drag.value) {
      if (Math.hypot(event.clientX - pressed.x, event.clientY - pressed.y) < THRESHOLD_PX) {
        return
      }
      pressed.element.setPointerCapture(pressed.pointerId)
    }
    const { group, id } = pressed
    drag.value = { group, id, ...targetAt(group, event.clientX, event.clientY) }
  }

  async function release(event) {
    if (event.pointerId !== pressed.pointerId) {
      return
    }
    const dropped = drag.value
    finish()
    if (!dropped) {
      return
    }
    swallowClick = true
    if (dropped.targetId === null) {
      return
    }
    saving = true
    try {
      await onDrop(dropped)
    } catch (err) {
      console.error(err)
    } finally {
      saving = false
    }
  }

  function cancel(event) {
    if (event.pointerId === pressed.pointerId) {
      finish()
    }
  }

  function lost(event) {
    if (event.target === pressed.element || !pressed.element.isConnected) {
      cancel(event)
    }
  }

  function forgetDrag() {
    swallowClick = false
  }

  function filterClick(event) {
    if (swallowClick && event.detail > 0) {
      event.preventDefault()
      event.stopPropagation()
    }
    swallowClick = false
  }

  onBeforeUnmount(finish)

  return { drag, press, forgetDrag, filterClick }
}
