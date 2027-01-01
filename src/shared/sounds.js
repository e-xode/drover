import { defaultStorage } from './storage'

const KEY = 'drover.sounds'

export const SOUNDS = ['start', 'sent', 'cancelled', 'unsent', 'ended']
export const DEFAULT_SOUNDS = Object.freeze({ on: true, off: Object.freeze([]) })

export function readSoundSettings(storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return DEFAULT_SOUNDS
  }
  try {
    const kept = JSON.parse(store.getItem(KEY) ?? '{}')
    return {
      on: kept?.on !== false,
      off: Array.isArray(kept?.off) ? SOUNDS.filter((name) => kept.off.includes(name)) : []
    }
  } catch (err) {
    console.error(err)
    return DEFAULT_SOUNDS
  }
}

export function writeSoundSettings(settings, storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return
  }
  try {
    store.setItem(KEY, JSON.stringify(settings))
  } catch (err) {
    console.error(err)
  }
}

export function plays(settings, name) {
  return settings.on && !settings.off.includes(name)
}

export function audible(play, settings) {
  return (name, hush) => (plays(settings(), name) ? play(name, hush) : Promise.resolve())
}

export async function withStartSound(cues, settings, dictate, awake, hush) {
  if (!plays(settings, 'start')) {
    return dictate()
  }
  cues.wake()
  let beeping = Promise.resolve()
  const outcome = await dictate(() => (beeping = cues.play('start', hush)))
  if (!awake()) {
    await beeping
    await cues.rest()
  }
  return outcome
}
