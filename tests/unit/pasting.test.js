import { readFileSync } from 'node:fs'
import { describe, expect, it, vi } from 'vitest'
import { createMockBackend } from '../../src/backend/mock'
import { clipboardText, pasteInto } from '../../src/panes/pasting'

function terminal(bracketedPasteMode) {
  const pasted = []
  return { pasted, modes: { bracketedPasteMode }, paste: (text) => pasted.push(text) }
}

async function pasted(text, bracketed) {
  const target = terminal(bracketed)
  pasteInto(target, await clipboardText(async () => text))
  return target.pasted
}

describe('a paste from the clipboard', () => {
  it('keeps its lines where the program takes them as one block, and is one line elsewhere', async () => {
    expect(await pasted('one\r\n  two\n', true)).toEqual(['one\n  two'])
    expect(await pasted('one\r\n  two\n', false)).toEqual(['one two'])
  })

  it('cannot end the bracketed paste early, nor press Enter', async () => {
    expect(await pasted('safe\x1b[201~\nrm -rf x\r\n', true)).toEqual(['safe[201~\nrm -rf x'])
  })

  it('is nothing from an empty clipboard or a refused one, which is reported', async () => {
    const reported = vi.spyOn(console, 'error').mockImplementation(() => {})
    expect(await clipboardText(createMockBackend('?clipboard=empty').clipboardRead)).toBe('')
    expect(reported).not.toHaveBeenCalled()
    expect(await clipboardText(createMockBackend('?clipboard=refused').clipboardRead)).toBe('')
    expect(reported).toHaveBeenCalledTimes(1)
    expect(await clipboardText(createMockBackend('').clipboardRead)).toContain('\n')
    reported.mockRestore()
  })

  it('is read for an attached terminal only, and goes to that one once what was held is parsed', () => {
    const pane = readFileSync(new URL('../../src/panes/TerminalPane.vue', import.meta.url), 'utf8')
    expect(pane).toMatch(
      /if \(!isAttached\(\)\) \{\s*return\s*\}\s*const through = connection\s*const text = await clipboardText\(backend\.clipboardRead\)\s*await new Promise\(\(resolve\) => terminal\.write\('', resolve\)\)\s*if \(disposed \|\| !stillAttached\(through, connection\)\) \{\s*return/
    )
  })
})
