import { defaultStorage } from './storage'

const KEY = 'drover.keyword'
export const KEYWORDS = ['majordome', 'ok majordome', 'ok capitaine']
export const DEFAULT_KEYWORD = 'ok majordome'

export function readKeyword(storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return DEFAULT_KEYWORD
  }
  try {
    const kept = store.getItem(KEY)
    return KEYWORDS.includes(kept) ? kept : DEFAULT_KEYWORD
  } catch (err) {
    console.error(err)
    return DEFAULT_KEYWORD
  }
}

export function writeKeyword(keyword, storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return
  }
  try {
    store.setItem(KEY, keyword)
  } catch (err) {
    console.error(err)
  }
}
