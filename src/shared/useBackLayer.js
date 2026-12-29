import { nextTick, onBeforeUnmount, watch } from 'vue'
import { createBackStack } from './backStack'

export const SCREEN_LAYER = 0
export const OVERLAY_LAYER = 1

let shared = null

function backStack() {
  if (!shared && globalThis.window?.matchMedia?.('(pointer: coarse)').matches) {
    shared = createBackStack(window.history, window)
  }
  return shared
}

export function useBackLayer(active, close, rank = OVERLAY_LAYER) {
  backStack()
  let release = null
  let gone = false

  function hold() {
    if (!gone && !release && active()) {
      release = backStack()?.add(rank, closed) ?? null
    }
  }

  function drop() {
    release?.()
    release = null
  }

  function closed() {
    release = null
    close()
    nextTick(hold)
  }

  watch(active, (on) => (on ? hold() : drop()), { immediate: true })
  onBeforeUnmount(() => {
    gone = true
    drop()
  })
}
