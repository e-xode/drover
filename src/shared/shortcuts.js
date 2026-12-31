import { defaultStorage } from './storage'

const KEY = 'drover.shortcuts'

export const DEFAULT_DICTATE = Object.freeze(['ctrl', 'shift', 'D'])

export const SHORTCUTS = [
  { name: 'fullscreen', combos: [['F11']], desktop: true },
  { name: 'copy', combos: [['ctrl', 'shift', 'C']] },
  { name: 'paste', combos: [['ctrl', 'V'], ['ctrl', 'shift', 'V']] },
  { name: 'eraseWord', combos: [['ctrl', 'backspace']] },
  { name: 'moveTab', combos: [['alt', 'left'], ['alt', 'right']] },
  { name: 'escape', combos: [['esc']] },
  { name: 'enter', combos: [['enter']] }
]

export const NAMED_KEYS = ['ctrl', 'shift', 'alt', 'left', 'right', 'up', 'down', 'backspace', 'delete', 'space', 'esc', 'enter']

const TOKENS = { ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down', Backspace: 'backspace', Delete: 'delete', ' ': 'space', Escape: 'esc', Enter: 'enter' }
const MODIFIER_KEYS = ['Control', 'Shift', 'Alt', 'Meta', 'AltGraph', 'CapsLock', 'NumLock', 'ScrollLock', 'OS']
const UNREADABLE_KEYS = ['Dead', 'Process', 'Unidentified']
const FUNCTION_KEY = /^F([1-9]|1[0-2])$/
const LETTER = /^[A-Z]$/
const MOST_KEYS = 4

export function shortcutsFor({ fullscreen }) {
  return SHORTCUTS.filter((shortcut) => fullscreen || !shortcut.desktop)
}

function tokenOf(key) {
  return TOKENS[key] || (key.length === 1 ? key.toUpperCase() : key)
}

export function comboOf({ key, ctrlKey, altKey, shiftKey }) {
  return [ctrlKey && 'ctrl', altKey && 'alt', shiftKey && 'shift', tokenOf(key)].filter(Boolean)
}

function sameCombo(one, other) {
  return one.length === other.length && one.every((token, index) => token === other[index])
}

export function isDefaultShortcut(combo) {
  return sameCombo(combo, DEFAULT_DICTATE)
}

export function pressesCombo(event, combo) {
  return !event.metaKey && !event.getModifierState?.('AltGraph') && sameCombo(comboOf(event), combo)
}

export function isModifierKey(key) {
  return MODIFIER_KEYS.includes(key)
}

export function refusalOf(event) {
  if (event.getModifierState?.('AltGraph') || (event.ctrlKey && event.altKey) || UNREADABLE_KEYS.includes(event.key)) {
    return { reason: 'altGr' }
  }
  if (event.metaKey) {
    return { reason: 'system' }
  }
  const combo = comboOf(event)
  const holder = SHORTCUTS.find((shortcut) => shortcut.combos.some((other) => sameCombo(other, combo)))
  if (holder) {
    return { reason: 'taken', name: holder.name }
  }
  const last = combo.at(-1)
  if (!event.ctrlKey && !event.altKey && !FUNCTION_KEY.test(last)) {
    return { reason: 'alone' }
  }
  return event.ctrlKey && !event.shiftKey && LETTER.test(last) ? { reason: 'letter' } : null
}

export function readDictateShortcut(storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return [...DEFAULT_DICTATE]
  }
  try {
    const kept = JSON.parse(store.getItem(KEY) ?? '{}')?.dictate
    const sound = Array.isArray(kept) && kept.length > 0 && kept.length <= MOST_KEYS && kept.every((token) => typeof token === 'string')
    return sound ? kept : [...DEFAULT_DICTATE]
  } catch (err) {
    console.error(err)
    return [...DEFAULT_DICTATE]
  }
}

export function writeDictateShortcut(combo, storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return
  }
  try {
    store.setItem(KEY, JSON.stringify({ dictate: combo }))
  } catch (err) {
    console.error(err)
  }
}
