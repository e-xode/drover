import { ref } from 'vue'
import { defaultStorage } from './storage'

const KEY = 'drover.columnWidth'

export const COLUMN_DEFAULT = 280
export const COLUMN_MIN = 240
export const COLUMN_MAX = 480
export const TERMINAL_MIN = 480

export const columnDragging = ref(false)

export function clampWidth(width, max = COLUMN_MAX) {
  return Math.round(Math.max(COLUMN_MIN, Math.min(width, max, COLUMN_MAX)))
}

export function widestColumn(room) {
  return clampWidth(room - TERMINAL_MIN)
}

export function readColumnWidth(storage) {
  try {
    const width = Number.parseFloat((storage ?? defaultStorage()).getItem(KEY))
    return Number.isFinite(width) ? clampWidth(width) : COLUMN_DEFAULT
  } catch (err) {
    console.error(err)
    return COLUMN_DEFAULT
  }
}

export function writeColumnWidth(width, storage) {
  try {
    ;(storage ?? defaultStorage()).setItem(KEY, String(clampWidth(width)))
  } catch (err) {
    console.error(err)
  }
}

export function clearColumnWidth(storage) {
  try {
    ;(storage ?? defaultStorage()).removeItem(KEY)
  } catch (err) {
    console.error(err)
  }
}
