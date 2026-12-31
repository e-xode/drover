import { oneLine, typedText } from '../shared/prompt'

export async function clipboardText(read) {
  try {
    return typedText(await read())
  } catch (err) {
    console.error(err)
    return ''
  }
}

export function pasteInto(terminal, text) {
  terminal.paste(terminal.modes.bracketedPasteMode ? text : oneLine(text))
}
