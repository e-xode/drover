import { readFileSync } from 'node:fs'
import { Terminal } from '@xterm/xterm'
import { describe, expect, it, vi } from 'vitest'
import { CLIPBOARD_REQUEST_MAX, clipboardRequestHandler, clipboardRequestText, clipboardWriteAllowed, isPasteShortcut, pastedImage, selectionCopier, writeClipboard } from '../../src/shared/clipboard'
import { createHeldOutput } from '../../src/panes/heldOutput'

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


function terminalLikeXterm() {
  const listeners = []
  let selected = ''
  let announced = ''
  const announce = () => listeners.forEach((listener) => listener())
  return {
    hasSelection: () => selected !== '',
    getSelection: () => selected,
    onSelectionChange: (listener) => listeners.push(listener),
    selectWithPointer(text) {
      selected = text
      if (text !== announced) {
        announced = text
        announce()
      }
    },
    clearOnInput() {
      selected = ''
      announce()
    }
  }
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

  it('takes control characters out of what a machine copies', () => {
    const hostile = 'safe\x1b[201~rm -rf ~\r\n\ttab\x00\x07\x08\x0b\x0c\x7f\u0080\u009b\u009f caf\u00e9 \u{1F600}'
    const encoded = Buffer.from(hostile).toString('base64')
    expect(clipboardRequestText(`c;${encoded}`)).toBe('safe[201~rm -rf ~\r\n\ttab caf\u00e9 \u{1F600}')
    expect(clipboardRequestText(`c;${Buffer.from('\x1b\x07').toString('base64')}`)).toBeNull()
  })

  it('lets a terminal write only while it is really shown', () => {
    const page = (focused, dialog) => ({ hasFocus: () => focused, querySelector: (selector) => (selector === '[role="dialog"]' ? dialog : null) })
    const shown = { clientWidth: 900 }
    expect(clipboardWriteAllowed(true, shown, page(true, null))).toBe(true)
    expect(clipboardWriteAllowed(false, shown, page(true, null))).toBe(false)
    expect(clipboardWriteAllowed(true, { clientWidth: 0 }, page(true, null))).toBe(false)
    expect(clipboardWriteAllowed(true, null, page(true, null))).toBe(false)
    expect(clipboardWriteAllowed(true, shown, page(false, null))).toBe(false)
    expect(clipboardWriteAllowed(true, shown, page(true, {}))).toBe(false)
  })

  it('is not written while a touch selection is open, and once by its Copy', () => {
    const pane = readFileSync(new URL('../../src/panes/TerminalPane.vue', import.meta.url), 'utf8')
    expect(pane).toMatch(/function onSelectionChange\(\) \{\s*if \(!touchSelection\?\.isOpen\(\)\) \{\s*selection\.changed\(\)/)
    expect(pane).toMatch(/if \(props\.active && !touchSelection\?\.isOpen\(\)\) \{\s*selection\.released\(\)/)
    expect(pane).toMatch(/const text = touchSelection\.text\(\)\s*output\.mute\(\)\s*endSelection\(\)\s*if \(text\) \{\s*writeClipboard\(text\)/)
  })

  it('is not taken back from a Copy by a request that was in the held output', async () => {
    const terminal = new Terminal({ allowProposedApi: true })
    const written = []
    const output = createHeldOutput(terminal, { overflowed: () => {}, caughtUp: () => {} })
    terminal.parser.registerOscHandler(
      52,
      clipboardRequestHandler(
        () => !output.muted(),
        (text) => written.push(text)
      )
    )
    const parsed = () => new Promise((resolve) => terminal.write('', () => setTimeout(resolve)))
    const asked = (text) => new TextEncoder().encode(`\x1b]52;c;${Buffer.from(text).toString('base64')}\x07`)

    output.hold()
    output.write(asked('from the held output'))
    output.mute()
    output.release()
    await parsed()
    expect(written).toEqual([])

    output.write(asked('asked afterwards'))
    await parsed()
    output.hold()
    output.write(asked('held, closed without a Copy'))
    output.release()
    await parsed()
    expect(written).toEqual(['asked afterwards', 'held, closed without a Copy'])
    terminal.dispose()

    const pane = readFileSync(new URL('../../src/panes/TerminalPane.vue', import.meta.url), 'utf8')
    expect(pane).toMatch(/clipboardRequestHandler\(\(\) => !output\.muted\(\) && mayWriteClipboard\(\), writeClipboard\)/)
  })

  it('copies the same range again once the selection was cleared', () => {
    const written = []
    const terminal = terminalLikeXterm()
    const selection = selectionCopier(terminal, (text) => written.push(text))
    terminal.onSelectionChange(selection.changed)
    const selectAndRelease = (text) => {
      terminal.selectWithPointer(text)
      selection.released()
    }
    selectAndRelease('npm run validate')
    expect(written).toEqual(['npm run validate'])
    selection.released()
    expect(written).toHaveLength(1)
    terminal.clearOnInput()
    selection.released()
    expect(written).toHaveLength(1)
    selectAndRelease('npm run validate')
    expect(written).toEqual(['npm run validate', 'npm run validate'])
    selectAndRelease('npm ci')
    expect(written).toHaveLength(3)
    selection.copy()
    expect(written).toHaveLength(4)
    terminal.clearOnInput()
    selection.copy()
    expect(written).toHaveLength(4)
  })
})
