import { readFileSync } from 'node:fs'
import { effectScope, reactive, ref } from 'vue'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createMockBackend } from '../../src/backend/mock'
import { createHoldRead } from '../../src/shared/holdRead'
import { DEFAULT_NOTICES } from '../../src/shared/notices'
import { draftId, draftOf, keepDraft } from '../../src/shared/prompt'
import { createSendControl } from '../../src/shared/sendControl'
import { SWAP_GUARD_MS } from '../../src/shared/tapGuard'
import { useDictation } from '../../src/shared/useDictation'
import { useSend } from '../../src/shared/useSend'
import { useBarPresses } from '../../src/shared/useBarPresses'
import { createFleetActions } from '../../src/stores/fleet'

const scopes = []

function scoped(run) {
  const scope = effectScope()
  scopes.push(scope)
  return scope.run(run)
}

afterEach(() => {
  scopes.splice(0).forEach((scope) => scope.stop())
  vi.restoreAllMocks()
})

function fakePane(kind = 'claude') {
  const pane = { kind: ref(kind), attached: ref(true), veiled: ref(false), connected: true, placed: true, written: [], disarmed: 0 }
  pane.control = scoped(() =>
    createSendControl({
      kind: () => pane.kind.value,
      attached: () => pane.attached.value,
      veiled: () => pane.veiled.value,
      connected: () => pane.connected,
      placed: () => pane.placed,
      write: (text) => pane.written.push(text),
      disarm: () => (pane.disarmed += 1)
    })
  )
  pane.submit = () => pane.control.submit()
  pane.edits = () => pane.control.edits()
  pane.settle = () => pane.settled?.()
  return pane
}

function offered(kind) {
  const pane = fakePane(kind)
  pane.control.inserted()
  pane.control.filled(true)
  return pane
}

function setup({ pane = offered(), reported = false, held = '' } = {}) {
  const reads = []
  const reports = []
  const onScreen = ref('m1/tab-1')
  const send = useSend({
    readHold: () => new Promise((resolve, reject) => reads.push({ answer: (value = held) => resolve(value), fail: reject })),
    reports: () => reported,
    panes: () => ({ 'tab-1': pane }),
    shown: () => onScreen.value,
    report: (key) => reports.push(key)
  })
  return { pane, reads, reports, onScreen, send }
}

describe('what the arrow sends', () => {
  it('is one Enter, after the state of the tab was read', async () => {
    const { pane, reads, reports, send } = setup()
    const done = send.submit('tab-1')
    expect(send.sending.value).toBe(true)
    expect(pane.written).toEqual([])
    reads[0].answer()
    await done
    expect(pane.written).toEqual(['\r'])
    expect(send.sending.value).toBe(false)
    expect(reports).toEqual([''])
  })

  it('is one Enter for two taps', async () => {
    const { pane, reads, send } = setup()
    const first = send.submit('tab-1')
    const second = send.submit('tab-1')
    expect(reads).toHaveLength(1)
    reads[0].answer()
    await Promise.all([first, second])
    expect(pane.written).toEqual(['\r'])
  })

  it('is nothing to an agent that waits for an answer', async () => {
    const { pane, reads, reports, send } = setup({ reported: true, held: 'waiting' })
    const done = send.submit('tab-1')
    reads[0].answer()
    await done
    expect(pane.written).toEqual([])
    expect(reports).toEqual([''])
  })

  it('is nothing when the state of an agent that reports one could not be read, and says so', async () => {
    const { pane, reads, reports, send } = setup({ reported: true })
    const done = send.submit('tab-1')
    reads[0].answer('unread')
    await done
    expect(pane.written).toEqual([])
    expect(reports).toEqual(['', 'prompt.unsent'])
    expect(pane.control.sendable.value).toBe(true)
  })

  it('takes a failed read for one that could not be done', async () => {
    const error = vi.spyOn(console, 'error').mockImplementation(() => {})
    const { pane, reads, reports, send } = setup({ reported: true })
    const done = send.submit('tab-1')
    reads[0].fail(new Error('gone'))
    await done
    expect([pane.written, reports.at(-1), send.sending.value]).toEqual([[], 'prompt.unsent', false])
    error.mockRestore()
  })

  it('goes to an agent that reports no state without that guard', async () => {
    const { pane, reads, send } = setup()
    const done = send.submit('tab-1')
    reads[0].answer('unread')
    await done
    expect(pane.written).toEqual(['\r'])
  })

  it('is nothing once another screen is shown, or once something was typed during the read', async () => {
    for (const change of [({ onScreen }) => (onScreen.value = 'm1/tab-2'), ({ onScreen }) => (onScreen.value = ''), ({ pane }) => pane.control.pressed('a')]) {
      const harness = setup()
      const done = harness.send.submit('tab-1')
      change(harness)
      harness.reads[0].answer()
      await done
      expect(harness.pane.written).not.toContain('\r')
    }
  })

  it('ends the word being composed before the state is read, and is not cancelled by it', async () => {
    const { pane, reads, send } = setup()
    pane.settled = () => pane.control.pressed('word')
    const done = send.submit('tab-1')
    expect(pane.written).toEqual(['word'])
    reads[0].answer()
    await done
    expect(pane.written).toEqual(['word', '\r'])
  })

  it('keeps the arrow when something was typed during the read, and sends at the next press', async () => {
    const { pane, reads, send } = setup()
    const first = send.submit('tab-1')
    pane.control.pressed('a')
    reads[0].answer()
    await first
    expect([pane.written, pane.control.sendable.value]).toEqual([['a'], true])
    const second = send.submit('tab-1')
    reads[1].answer()
    await second
    expect(pane.written).toEqual(['a', '\r'])
  })

  it('is nothing from a shell, where nothing is offered', async () => {
    const { pane, reads, send } = setup({ pane: offered('bash') })
    expect(pane.control.pending.value).toBe(false)
    const done = send.submit('tab-1')
    reads[0].answer()
    await done
    expect(pane.written).toEqual([])
  })
})

function element() {
  const listeners = new Map()
  return {
    addEventListener: (type, listener, capture) => capture && listeners.set(type, listener),
    removeEventListener: (type) => listeners.delete(type),
    happen: (type, event) => listeners.get(type)?.(event)
  }
}

describe('when the arrow is offered', () => {
  it('waits for Claude Code to show the words, and goes once its prompt is emptied', () => {
    const { control } = fakePane('claude')
    control.filled(true)
    expect(control.pending.value).toBe(false)
    control.inserted()
    control.filled(false)
    expect([control.pending.value, control.sendable.value]).toEqual([true, false])
    control.filled(true)
    expect(control.sendable.value).toBe(true)
    control.inserted()
    expect(control.sendable.value).toBe(true)
    control.filled(false)
    expect([control.pending.value, control.sendable.value]).toEqual([false, false])
  })

  it('waits for OpenCode to show the words too, goes once its prompt is emptied, and never comes for a shell', () => {
    const pane = fakePane('opencode')
    pane.control.inserted()
    expect([pane.control.pending.value, pane.control.sendable.value]).toEqual([true, false])
    pane.control.filled(true)
    expect(pane.control.sendable.value).toBe(true)
    pane.control.filled(false)
    expect(pane.control.pending.value).toBe(false)
    expect(offered('bash').control.pending.value).toBe(false)
  })

  it('sends one Enter and disarms Ctrl', () => {
    const pane = offered()
    expect(pane.submit()).toBe(true)
    expect(pane.submit()).toBe(false)
    expect([pane.written, pane.disarmed]).toEqual([['\r'], 1])
  })

  it('sends nothing without a connection, a place on screen or an attached terminal', () => {
    for (const lack of [(pane) => (pane.connected = false), (pane) => (pane.placed = false), (pane) => (pane.veiled.value = true)]) {
      const pane = offered()
      lack(pane)
      expect(pane.submit()).toBe(false)
      expect(pane.written).toEqual([])
    }
  })

  it('offers nothing to send while the terminal is not attached, even to words pasted then', () => {
    const pane = fakePane()
    pane.attached.value = false
    pane.control.inserted()
    pane.control.filled(true)
    expect([pane.control.sendable.value, pane.submit()]).toEqual([false, false])
  })

  it('stays through a key, a composed word or a paste in the terminal, which are counted until the pane stops listening', () => {
    for (const type of ['keydown', 'input', 'compositionstart', 'paste']) {
      const pane = offered()
      const host = element()
      const unlisten = pane.control.listen(host)
      host.happen(type)
      expect([type, pane.control.sendable.value, pane.control.edits()]).toEqual([type, true, 1])
      unlisten()
      host.happen(type)
      expect(pane.control.edits()).toBe(1)
    }
  })

  it('stays through a key of the row, which is typed and counted', () => {
    const pane = offered()
    pane.control.pressed('\x1b[D')
    expect([pane.control.sendable.value, pane.control.edits(), pane.written]).toEqual([true, 1, ['\x1b[D']])
  })

  it('sends the corrected message with one Enter', () => {
    const pane = offered()
    const host = element()
    pane.control.listen(host)
    host.happen('keydown')
    pane.control.filled(true)
    expect([pane.submit(), pane.written]).toEqual([true, ['\r']])
  })

  it('goes once the keyboard Enter emptied the prompt', () => {
    const pane = offered()
    const host = element()
    pane.control.listen(host)
    host.happen('keydown')
    pane.control.filled(false)
    expect([pane.control.pending.value, pane.submit()]).toEqual([false, false])
  })

  it('counts what the keyboard puts in by itself, and not the steps of a composed word twice', () => {
    const pane = offered()
    const host = element()
    pane.control.listen(host)
    host.happen('input', { inputType: 'insertCompositionText' })
    host.happen('input', { inputType: 'insertFromComposition' })
    expect(pane.control.edits()).toBe(0)
    host.happen('input', { inputType: 'insertReplacementText' })
    host.happen('input', { inputType: 'insertText' })
    expect(pane.control.edits()).toBe(2)
  })

  it('counts from the last dictated words, and keeps the count through another paste', () => {
    const pane = offered()
    pane.control.edited()
    pane.control.inserted()
    expect(pane.control.edits()).toBe(1)
    pane.control.dictated()
    expect(pane.control.edits()).toBe(0)
  })

  it('is withdrawn for good by a lost or silent connection', () => {
    const pane = offered()
    pane.attached.value = false
    pane.attached.value = true
    expect([pane.control.pending.value, pane.submit()]).toEqual([false, false])
  })

  it('is withdrawn for good by another program in the tab', () => {
    const pane = offered()
    pane.kind.value = 'bash'
    expect(pane.submit()).toBe(false)
    pane.kind.value = 'claude'
    expect([pane.control.pending.value, pane.submit()]).toEqual([false, false])
  })

  it('keeps the tap that follows a send away from the terminal', () => {
    let now = 10000
    vi.spyOn(performance, 'now').mockImplementation(() => now)
    const pane = offered()
    expect(pane.control.acceptsTap()).toBe(true)
    pane.submit()
    expect(pane.control.acceptsTap()).toBe(false)
    now += SWAP_GUARD_MS
    expect(pane.control.acceptsTap()).toBe(true)
  })

  it('keeps the arrow, greyed, while the prompt of an unsent message is out of view', () => {
    const source = readFileSync(new URL('../../src/components/SessionPane.vue', import.meta.url), 'utf8')
    expect(source).toMatch(/sendable = computed\(\(\) => unplaced\.value \|\| Boolean\(activePane\.value\?\.sendable\)\)/)
    expect(source).toMatch(/:unplaced="unplaced"/)
  })

  it('is wired to the terminal pane', () => {
    const source = readFileSync(new URL('../../src/panes/TerminalPane.vue', import.meta.url), 'utf8')
    for (const wiring of [
      /kind: \(\) => props\.tab\.kind,\s*attached: \(\) => state\.value === 'attached',\s*veiled: \(\) => Boolean\(veil\.value\),\s*connected: isAttached,\s*placed: \(\) => prompted\.value,\s*write: send,/,
      /unlisten = sendControl\.listen\(host\.value\)/,
      /unlisten\?\.\(\)/,
      /sendControl\.inserted\(\)\s*promptWatcher\?\.refresh\(\)/,
      /sendControl\.pressed\(sequence\)/,
      /settleInput\(\)\s*sendControl\.dictated\(\)\s*paste\(spaced/,
      /settleInput\(\)\s*sendControl\.edited\(\)\s*paste\(text\)/,
      /sendControl\.edited\(\)\s*terminal\.paste\(`\$\{path\} `\)/,
      /edits: sendControl\.edits,\s*settle\(\) \{\s*if \(shown\(\) && sendControl\.sendable\.value && prompted\.value\) \{\s*settleInput\(\)/,
      /!sendControl\.acceptsTap\(\)/,
      /wanted: \(\) => sendControl\.pending\.value,\s*found: \(value\) => \(prompted\.value = value\),\s*filled: sendControl\.filled/,
      /submit\(\) \{\s*return closing\.enter\(\) && sendControl\.submit\(\)\s*\},\s*sendable: computed\(\(\) => sendControl\.sendable\.value && prompted\.value\),/,
      /unplaced: computed\(\(\) => sendControl\.sendable\.value && !prompted\.value\),/,
      /unwatchKeyboard = whenKeyboardHides\(\(\) => muteKeyboard\(terminal\.textarea\)\)/,
      /unwatchKeyboard\?\.\(\)/
    ]) {
      expect(source).toMatch(wiring)
    }
  })
})

async function states(code) {
  const state = reactive({ machines: [], sessions: {}, status: {}, engine: {}, windows: {}, selection: null, activeTab: {}, seen: {}, hidden: [], peeked: [], quiet: [], noticeSettings: DEFAULT_NOTICES, notices: [], resumes: 0 })
  const api = createMockBackend('')
  const actions = createFleetActions(api, state)
  state.machines = await api.machinesList()
  await actions.refreshSessions('m1')
  const session = () => state.sessions.m1[0]
  const held = createHoldRead({
    machineId: () => 'm1',
    tabs: () => session().tabs,
    refresh: (machineId) => actions.refreshSessions(machineId),
    status: (machineId) => state.status[machineId],
    reportedBefore: actions.reportsStates
  })
  const listing = api.sessionsList
  const refuse = () => (api.sessionsList = async () => ({ sessions: [], engine: { code } }))
  const answerAgain = () => (api.sessionsList = listing)
  const listWith = (refusal) => (api.sessionsList = async (machineId) => ({ ...(await listing(machineId)), engine: { code: refusal } }))
  return { state, actions, held, session, refuse, answerAgain, listWith }
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 20))
const AGENT = 'drv_api_claude_1'

describe('a tab whose engine can no longer tell its state', () => {
  it.each(['engine_lost', 'engine_version', 'engine_unreachable', 'engine_unsafe'])('is not read when the machine says %s, and is still known to report', async (code) => {
    const { held, session, refuse, answerAgain } = await states(code)
    expect(await held.readHold(AGENT)).toBe('')
    refuse()
    expect(await held.readHold(AGENT)).toBe('unread')
    expect(session().tabs[0]).toMatchObject({ tmuxName: AGENT, engine: true, state: null })
    expect(await held.readHold(AGENT)).toBe('unread')
    expect(held.reports(AGENT)).toBe(true)
    answerAgain()
    expect(await held.readHold(AGENT)).toBe('')
  })

  it.each(['engine_required', 'engine_unusable'])('is read as listed when the machine says %s', async (code) => {
    const { held, listWith } = await states(code)
    await listWith(code)
    expect(await held.readHold(AGENT)).toBe('')
  })

  it('gets no Enter from the arrow, which says so', async () => {
    const { held, refuse } = await states('engine_unreachable')
    const pane = offered()
    const reports = []
    const send = useSend({ ...held, panes: () => ({ [AGENT]: pane }), shown: () => `m1/${AGENT}`, report: (key) => reports.push(key) })
    refuse()
    await send.submit(AGENT)
    await send.submit(AGENT)
    expect(pane.written).toEqual([])
    expect(reports.filter(Boolean)).toEqual(['prompt.unsent', 'prompt.unsent'])
  })

  it('keeps a dictation instead of pasting it, until the engine answers', async () => {
    const { actions, held, session, refuse, answerAgain, state } = await states('engine_unreachable')
    const inserted = []
    const pane = { attached: true, insert: (text) => inserted.push(text) }
    const dictation = scoped(() =>
      useDictation({
        ...held,
        dictate: async () => 'run the tests',
        shown: () => draftId('m1', AGENT),
        panes: () => ({ [AGENT]: pane }),
        scope: () => 'api',
        tabs: () => session().tabs,
        idOf: (name) => draftId('m1', name),
        status: () => state.status.m1,
        report: () => {}
      })
    )
    refuse()
    await actions.refreshSessions('m1')
    await dictation.listen(AGENT)
    await settle()
    expect(inserted).toEqual([])
    expect(draftOf(draftId('m1', AGENT))).toBe('run the tests')
    answerAgain()
    await actions.refreshSessions('m1')
    await settle()
    expect(inserted).toEqual(['run the tests'])
    keepDraft(draftId('m1', AGENT), '')
  })

  it('is still known to report once its session is renamed', async () => {
    const { actions } = await states('engine_unreachable')
    expect(actions.reportsStates('m1', AGENT)).toBe(true)
    expect(actions.reportsStates('m1', 'drv_api_bash_2')).toBe(false)
    await actions.renameSession('m1', 'api', 'core')
    expect(actions.reportsStates('m1', 'drv_core_claude_1')).toBe(true)
  })
})

describe('the fingers on the two controls', () => {
  let now = 0

  beforeEach(() => {
    now = 10000
    vi.spyOn(performance, 'now').mockImplementation(() => now)
  })

  function controls(start = {}, { after = SWAP_GUARD_MS } = {}) {
    const live = ref({ place: {}, recording: false, paired: false, arrow: false, ...start })
    const done = []
    const presses = scoped(() =>
      useBarPresses({
        live: () => live.value,
        dictate: () => done.push('dictate'),
        stop: () => done.push('stop'),
        send: () => done.push('send')
      })
    )
    const change = (next) => (live.value = { ...live.value, ...next })
    now += after
    return { ...presses, change, done }
  }

  const finger = (target) => ({ preventDefault() {}, currentTarget: target, changedTouches: [{ identifier: 1, clientX: 5, clientY: 5 }] })
  const button = { disabled: false, getBoundingClientRect: () => ({ left: 0, top: 0, right: 48, bottom: 48 }) }
  const tap = (press) => {
    press.touchstart(finger(button))
    press.touchend(finger(button))
  }

  it('does not send with a tap that comes as the greyed arrow wakes up', () => {
    const { arrow, change, done } = controls({ place: true, paired: true, arrow: true, unplaced: true })
    now += 1000
    change({ unplaced: false })
    now += 100
    tap(arrow)
    expect(done).toEqual([])
    now += 1000
    tap(arrow)
    expect(done).toEqual(['send'])
  })

  it('do not start a new dictation with the second tap of a double tap on the square', () => {
    const { mic, change, done } = controls({ recording: true, paired: true })
    tap(mic)
    change({ recording: false })
    now += 100
    tap(mic)
    expect(done).toEqual(['stop'])
    now += SWAP_GUARD_MS
    tap(mic)
    expect(done).toEqual(['stop', 'dictate'])
  })

  it('wait half a second once the controls are drawn, and once they have a place again', () => {
    const { mic, change, done } = controls({}, { after: 100 })
    tap(mic)
    expect(done).toEqual([])
    now += SWAP_GUARD_MS
    tap(mic)
    change({ place: null })
    now += SWAP_GUARD_MS
    change({ place: {} })
    now += 100
    tap(mic)
    expect(done).toEqual(['dictate'])
    now += SWAP_GUARD_MS
    tap(mic)
    expect(done).toEqual(['dictate', 'dictate'])
  })

  it('stop a dictation however soon', () => {
    const { mic, change, done } = controls()
    change({ recording: true, paired: true })
    tap(mic)
    expect(done).toEqual(['stop'])
  })

  it('do not send with a tap meant for what was there before the arrow', () => {
    const { arrow, mic, change, done } = controls({ paired: true })
    change({ arrow: true })
    now += 100
    tap(arrow)
    expect(done).toEqual([])
    now += SWAP_GUARD_MS
    tap(arrow)
    expect(done).toEqual(['send'])
    change({ arrow: false, paired: false })
    now += 100
    tap(mic)
    expect(done).toEqual(['send'])
  })

  it('keep under a finger what was there when it came down', () => {
    const { mic, shown, change, done } = controls({ recording: true, paired: true })
    mic.touchstart(finger(button))
    change({ recording: false, arrow: true })
    expect(shown.value).toMatchObject({ recording: true, arrow: false })
    mic.touchend(finger(button))
    expect(done).toEqual(['stop'])
    expect(shown.value).toMatchObject({ recording: false, arrow: true })
  })
})

describe('how long a state read is waited for', () => {
  it('is three seconds, or as long as the caller asks', async () => {
    vi.useFakeTimers()
    const held = createHoldRead({
      machineId: () => 'm1',
      tabs: () => [{ tmuxName: 'tab-1', kind: 'claude' }],
      refresh: () => new Promise((resolve) => setTimeout(resolve, 5000)),
      status: () => ({ state: 'ok' }),
      reportedBefore: () => false
    })
    const usual = held.readHold('tab-1')
    const patient = held.readHold('tab-1', 8000)
    await vi.advanceTimersByTimeAsync(5000)
    expect([await usual, await patient]).toEqual(['unread', ''])
    vi.useRealTimers()
  })
})
