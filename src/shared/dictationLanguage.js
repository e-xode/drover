import { defaultStorage } from './storage'

const KEY = 'drover.dictation'
const AUTO = 'auto'
const LANGUAGES = [AUTO, 'en', 'fr']

export function readDictationLanguage(storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return AUTO
  }
  try {
    const kept = store.getItem(KEY)
    return LANGUAGES.includes(kept) ? kept : AUTO
  } catch (err) {
    console.error(err)
    return AUTO
  }
}

export function writeDictationLanguage(language, storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return
  }
  try {
    store.setItem(KEY, language)
  } catch (err) {
    console.error(err)
  }
}

export function spokenLanguage(dictation, drover) {
  return dictation === AUTO ? drover : dictation
}
