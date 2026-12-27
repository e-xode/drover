export function pastedImage(clipboard) {
  if (!clipboard || clipboard.getData('text/plain')) {
    return null
  }
  const item = Array.from(clipboard.items || []).find((entry) => entry.kind === 'file' && entry.type.startsWith('image/'))
  return item?.getAsFile() || null
}

export function isPasteShortcut(event) {
  return Boolean(event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === 'v'
}
