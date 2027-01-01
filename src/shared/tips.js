export const TIP_DELAY_MS = 400

const HOSTS = '[data-tip]'
const SHOWN = 'tip--shown'

export function placeTip(target, size, bounds) {
  const above = target.top - size.height
  const below = target.bottom
  const under = above < bounds.top && below + size.height <= bounds.bottom
  const centred = target.left + (target.width - size.width) / 2
  return {
    top: under ? below : Math.max(above, bounds.top),
    left: Math.max(bounds.left, Math.min(centred, bounds.right - size.width))
  }
}

export function watchTips({ page, view, frame, tip, bubble }) {
  const observer = new view.MutationObserver(redraw)
  let host = null
  let byFocus = false
  let byTouch = false
  let shown = false
  let timer = null

  function hide() {
    clearTimeout(timer)
    observer.disconnect()
    shown = false
    tip.classList.remove(SHOWN)
  }

  function leave() {
    hide()
    host = null
  }

  function draw() {
    const text = host.getAttribute('data-tip')
    if (!text || !host.isConnected || host.getClientRects().length === 0) {
      return false
    }
    bubble.textContent = text
    const bounds = frame.getBoundingClientRect()
    const { left, top } = placeTip(host.getBoundingClientRect(), tip.getBoundingClientRect(), bounds)
    tip.style.left = `${left - bounds.left}px`
    tip.style.top = `${top - bounds.top}px`
    return true
  }

  function reveal() {
    if (!draw()) {
      return
    }
    shown = true
    tip.classList.add(SHOWN)
    observer.observe(host, { attributeFilter: ['data-tip'] })
    for (let node = host.parentNode; node; node = node.parentNode) {
      observer.observe(node, { childList: true, attributeFilter: ['class', 'style'] })
    }
  }

  function redraw() {
    if (shown && !draw()) {
      hide()
    }
  }

  function arm(next, focused) {
    leave()
    host = next
    byFocus = focused
    timer = setTimeout(reveal, TIP_DELAY_MS)
  }

  function entered(event) {
    byTouch = event.pointerType !== 'mouse'
    const next = byTouch ? null : event.target.closest?.(HOSTS)
    if (next && next !== host) {
      arm(next, false)
    }
  }

  function left(event) {
    if (host && !byFocus && host.contains(event.target) && !host.contains(event.relatedTarget)) {
      leave()
    }
  }

  function focused(event) {
    const next = event.target.closest?.(HOSTS)
    if (next && !byTouch && event.target.matches(':focus-visible')) {
      arm(next, true)
    }
  }

  function blurred(event) {
    if (byFocus && host?.contains(event.target)) {
      leave()
    }
  }

  function pressed(event) {
    byTouch = event.pointerType !== 'mouse'
    if (host) {
      hide()
    }
  }

  function typed() {
    byTouch = false
    if (host) {
      hide()
    }
  }

  function scrolled(event) {
    if (shown && event.target.contains(host)) {
      hide()
    }
  }

  function away() {
    if (host) {
      hide()
    }
  }

  const listeners = [
    [page, 'pointerover', entered, true],
    [page, 'pointerout', left, true],
    [page, 'focusin', focused, true],
    [page, 'focusout', blurred, true],
    [page, 'pointerdown', pressed, true],
    [page, 'scroll', scrolled, true],
    [view, 'keydown', typed, true],
    [view, 'blur', away, false]
  ]
  for (const [on, type, act, capture] of listeners) {
    on.addEventListener(type, act, { capture, passive: true })
  }

  return () => {
    leave()
    for (const [on, type, act, capture] of listeners) {
      on.removeEventListener(type, act, { capture })
    }
  }
}
