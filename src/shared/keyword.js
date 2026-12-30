import { defaultStorage } from './storage'

const KEY = 'drover.keyword'
export const KEYWORDS = ['ok majordome', 'ok capitaine']

export function readKeyword(storage) {
  const store = storage ?? defaultStorage()
  if (!store) {
    return KEYWORDS[0]
  }
  try {
    const kept = store.getItem(KEY)
    return KEYWORDS.includes(kept) ? kept : KEYWORDS[0]
  } catch (err) {
    console.error(err)
    return KEYWORDS[0]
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
