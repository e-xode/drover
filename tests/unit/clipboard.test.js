import { describe, expect, it, vi } from 'vitest'
import { CLIPBOARD_REQUEST_MAX, clipboardRequestHandler, clipboardRequestText, isPasteShortcut, pastedImage, writeClipboard } from '../../src/shared/clipboard'

const COPIED = 'caf\u00e9 \u{1F600} \u2192 done'
const ENCODED = Buffer.from(COPIED).toString('base64')
const ENDED_BY_BELL = `\x1b]52;c;${ENCODED}\x07`
const OPENCODE = `\x1b]52;c;${ENCODED}\x1b\\`
const OPENCODE_PRIMARY = `\x1b]52;p;${ENCODED}\x1b\\`
const OPENCODE_IN_TMUX = `\x1bPtmux;\x1b\x1b]52;c;${ENCODED}\x1b\x1b\\\x1b\\`
const TMUX_LOAD_BUFFER = `\x1b]52;;${ENCODED}\x07`

function passedOnByTmux(sequence) {
  return sequence.slice('\x1bPtmux;'.length, -'\x1b\\'.length).replaceAll('\x1b\x1b', '\x1b')
}

function request(sequence) {
  const ending = sequence.endsWith('\x07') ? 1 : 2
  return sequence.slice('\x1b]52;'.length, -ending)
}


function clipboard(text, types) {
  return {
    getData: () => text,
    items: types.map((type) => ({ kind: type.startsWith('image/') ? 'file' : 'string', type, getAsFile: () => type }))
  }
}

describe('clipboard', () => {
  it('takes an image only when there is no text to paste', () => {
    expect(pastedImage(clipboard('', ['text/html', 'image/png']))).toBe('image/png')
    expect(pastedImage(clipboard('hello', ['image/png']))).toBeNull()
    expect(pastedImage(clipboard('', []))).toBeNull()
    expect(pastedImage(null)).toBeNull()
  })

  it('leaves Ctrl+V to the system so the paste event fires', () => {
    expect(isPasteShortcut({ ctrlKey: true, key: 'v' })).toBe(true)
    expect(isPasteShortcut({ ctrlKey: true, shiftKey: true, key: 'V' })).toBe(true)
    expect(isPasteShortcut({ ctrlKey: true, altKey: true, key: 'v' })).toBe(false)
    expect(isPasteShortcut({ ctrlKey: false, key: 'v' })).toBe(false)
  })

  it('reads what an agent writes when it copies, directly or through tmux', () => {
    expect(clipboardRequestText(request(ENDED_BY_BELL))).toBe(COPIED)
    expect(clipboardRequestText(request(OPENCODE))).toBe(COPIED)
    expect(passedOnByTmux(OPENCODE_IN_TMUX)).toBe(OPENCODE)
    expect(clipboardRequestText(request(TMUX_LOAD_BUFFER))).toBe(COPIED)
    expect(clipboardRequestText(request(OPENCODE_PRIMARY))).toBeNull()
  })

  it('never reads a request to hand the clipboard over, nor a malformed one', () => {
    for (const refused of ['c;?', ';?', '?', 'c;', 'c', '', 'c;aGVs bG8=', 'c;aGVsbG8=;c;aGk=', 'c;!', 'p;aGk=', 'c;=aGk']) {
      expect(clipboardRequestText(refused), refused).toBeNull()
    }
    expect(clipboardRequestText('c;aGk')).toBe('hi')
    expect(clipboardRequestText('s0;aGk=')).toBe('hi')
  })

  it('refuses a request longer than the limit', () => {
    expect(clipboardRequestText(`c;${'QUFB'.repeat(CLIPBOARD_REQUEST_MAX / 4)}`)).toHaveLength((CLIPBOARD_REQUEST_MAX / 4) * 3)
    expect(clipboardRequestText(`c;${'QUFB'.repeat(CLIPBOARD_REQUEST_MAX / 4 + 1)}`)).toBeNull()
  })

  it('writes only for a terminal that is allowed to, and always takes the sequence', () => {
    const written = []
    let allowed = false
    const handle = clipboardRequestHandler(
      () => allowed,
      (text) => written.push(text)
    )
    expect(handle(request(OPENCODE))).toBe(true)
    expect(written).toEqual([])
    allowed = true
    expect(handle('c;?')).toBe(true)
    expect(handle(request(ENDED_BY_BELL))).toBe(true)
    expect(written).toEqual([COPIED])
  })

  it('reports a clipboard that refuses instead of throwing', async () => {
    const refusal = new Error('NotAllowedError')
    const reported = vi.spyOn(console, 'error').mockImplementation(() => {})
    await writeClipboard('text', { writeText: () => Promise.reject(refusal) })
    expect(reported).toHaveBeenCalledWith(refusal)
    reported.mockRestore()
    const taken = []
    await writeClipboard('text', { writeText: async (text) => taken.push(text) })
    expect(taken).toEqual(['text'])
  })
})
