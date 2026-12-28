import { base64ToBytes } from './bytes'

export const CLIPBOARD_REQUEST_MAX = 1048576
const BASE64 = /^[A-Za-z0-9+/]+={0,2}$/
const decoder = new TextDecoder()

function namesClipboard(targets) {
  return targets === '' || /[cs]/.test(targets)
}

export function clipboardRequestText(request) {
  const separator = request.indexOf(';')
  const payload = request.slice(separator + 1)
  if (separator < 0 || !namesClipboard(request.slice(0, separator))) {
    return null
  }
  if (payload.length > CLIPBOARD_REQUEST_MAX || !BASE64.test(payload)) {
    return null
  }
  try {
    return decoder.decode(base64ToBytes(payload)) || null
  } catch (err) {
    console.error(err)
    return null
  }
}

export function clipboardRequestHandler(allowed, write) {
  return (request) => {
    const text = allowed() ? clipboardRequestText(request) : null
    if (text) {
      write(text)
    }
    return true
  }
}

export async function writeClipboard(text, clipboard = navigator.clipboard) {
  try {
    await clipboard.writeText(text)
  } catch (err) {
    console.error(err)
  }
}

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
