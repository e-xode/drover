import { readFileSync } from 'node:fs'
import { Terminal } from '@xterm/xterm'
import { describe, expect, it, vi } from 'vitest'
import { effectScope, nextTick, ref } from 'vue'
import { createHeldOutput } from '../../src/panes/heldOutput'
import { useSelectionClosing } from '../../src/panes/selectionClosing'

function setup({ behind = false } = {}) {
  const shown = ref(true)
  const veiled = ref(false)
  const state = { behind }
  const end = vi.fn()
  const closing = effectScope().run(() =>
    useSelectionClosing({ shown: () => shown.value, veiled: () => veiled.value, behind: () => state.behind, end })
  )
  return { shown, veiled, state, end, closing }
}

describe('what closes a selection from outside it', () => {
  it('is the tab leaving the screen, not coming back to it', async () => {
    const { shown, end } = setup()
    shown.value = false
    await nextTick()
    expect(end).toHaveBeenCalledTimes(1)
    shown.value = true
    await nextTick()
    expect(end).toHaveBeenCalledTimes(1)
  })

  it('is a veil over the terminal, not its removal', async () => {
    const { veiled, end } = setup()
    veiled.value = true
    await nextTick()
    expect(end).toHaveBeenCalledTimes(1)
    veiled.value = false
    await nextTick()
    expect(end).toHaveBeenCalledTimes(1)
  })

  it('is a key of the bar, which is sent', () => {
    const { closing, end } = setup()
    expect(closing.key('\x1b')).toBe(true)
    expect(closing.key('\r')).toBe(true)
    expect(closing.enter()).toBe(true)
    expect(end).toHaveBeenCalledTimes(3)
  })

  it('keeps back Enter and the answer digits, and nothing else, while the screen is out of date', () => {
    const { closing, end, state } = setup({ behind: true })
    end.mockImplementation(() => expect(state.behind).toBe(true))
    expect(closing.key('\r')).toBe(false)
    expect(closing.enter()).toBe(false)
    expect(closing.key('1')).toBe(false)
    expect(closing.key('\x1b')).toBe(true)
    expect(end).toHaveBeenCalledTimes(4)
  })

  it.each([
    ['output arrived meanwhile', ['later']],
    ['nothing did', []]
  ])('keeps back an Enter typed while output is held, when %s', async (_, arrived) => {
    const terminal = new Terminal({ allowProposedApi: true })
    const output = createHeldOutput(terminal, { overflowed: () => {}, caughtUp: () => {} })
    const closing = effectScope().run(() =>
      useSelectionClosing({ shown: () => true, veiled: () => false, behind: output.behind, end: output.release })
    )
    const sent = []
    terminal._core.coreService.onUserInput(() => output.release())
    terminal.onData((text) => {
      if (closing.typed(text)) {
        sent.push(text)
      }
    })

    output.hold()
    arrived.forEach((text) => output.write(text))
    terminal.input('\r', true)
    expect(sent).toEqual([])

    await new Promise((resolve) => terminal.write('', () => setTimeout(resolve)))
    terminal.input('\r', true)
    output.hold()
    terminal.input('1', true)
    expect(sent).toEqual(['\r', '1'])
    terminal.dispose()
  })

  it('is wired to the terminal pane, its exit included', () => {
    const pane = readFileSync(new URL('../../src/panes/TerminalPane.vue', import.meta.url), 'utf8')
    for (const wiring of [
      /useSelectionClosing\(\{\s*shown: \(\) => props\.active,\s*veiled: \(\) => Boolean\(veil\.value\),\s*behind: \(\) => Boolean\(output\?\.behind\(\)\),\s*end: endSelection\s*\}\)/,
      /function onInput\(text\) \{\s*if \(closing\.typed\(text\) && !takeControl\(text\)\)/,
      /async function onExit\([^)]*\) \{\s*endSelection\(\)/,
      /sendKey\(sequence\) \{\s*if \(!closing\.key\(sequence\)\) \{\s*return false\s*\}/,
      /submit\(\) \{\s*return closing\.enter\(\) && sendControl\.submit\(\)/
    ]) {
      expect(pane).toMatch(wiring)
    }
  })
})
