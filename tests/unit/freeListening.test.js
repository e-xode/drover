import { effectScope, reactive, ref } from 'vue'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { forgetFormerListening, listeningDestination, readListeningAsked, writeListeningAsked } from '../../src/shared/listeningAsked'
import { draftId, draftOf, keepDraft } from '../../src/shared/prompt'
import { useDictation } from '../../src/shared/useDictation'
import { REDRAW_WAIT_MS, SEND_WAIT_MS, useFreeListening } from '../../src/shared/useFreeListening'
import { useSend } from '../../src/shared/useSend'
import { within } from '../../src/shared/within'

const ID = draftId('m1', 'tab-1')
const SOUND_MS = 100
const scopes = []

const flush = () => vi.advanceTimersByTimeAsync(0)

function fakePage() {
  const listeners = []
  const page = {
    visibilityState: 'visible',
    addEventListener: (name, listener) => listeners.push(listener),
    removeEventListener: (name, listener) => listeners.splice(listeners.indexOf(listener), 1),
    hide() {
      page.visibilityState = 'hidden'
      listeners.slice().forEach((listener) => listener())
    }
  }
  return page
}

function fakePane(events) {
  const pane = reactive({
    ready: true,
    attached: true,
    pasteBlocked: '',
    sendable: false,
    typedAlready: '',
    keys: 0,
    shown: '',
    edits() {
      return pane.keys
    },
    input() {
      return pane.typedAlready || 'empty'
    },
    preview(text) {
      pane.shown = text
    },
    insert(text) {
      events.push(['insert', text])
      pane.sendable = true
      return true
    },
    submit() {
      events.push(['enter'])
      pane.sendable = false
      return true
    }
  })
  return pane
}

function setup({ lateReady = false, refused = '', silent = [] } = {}) {
  const events = []
  const page = fakePage()
  vi.stubGlobal('document', page)
  const onScreen = ref(ID)
  const listing = ref({ state: 'ok' })
  const session = reactive({ name: 'api', tabs: [{ tmuxName: 'tab-1', kind: 'claude', state: null }, { tmuxName: 'tab-2', kind: 'claude', state: null }] })
  const panes = ref({ 'tab-1': fakePane(events), 'tab-2': fakePane(events) })
  const sessions = []
  const away = []
  const reports = []
  const tabNamed = (name) => session.tabs.find((tab) => tab.tmuxName === name)
  const readHold = async (name) => (tabNamed(name)?.state?.name === 'waiting' ? 'waiting' : '')
  const report = (key) => reports.push(key)
  const holds = { deliver: readHold, send: readHold, hush: async () => {} }
  const dictating = ref(false)
  const spokenTo = ref('server https://voice.example.test')

  function make() {
    const scope = effectScope()
    scopes.push(scope)
    return scope.run(() => {
      const dictation = useDictation({
        dictate: async () => '',
        halt: async () => {},
        drop: async () => {},
        shown: () => onScreen.value,
        readHold: (name, wait) => holds.deliver(name, wait),
        reports: () => false,
        panes: () => panes.value,
        scope: () => session.name,
        tabs: () => session.tabs,
        idOf: (name) => draftId('m1', name),
        status: () => listing.value,
        report
      })
      const { submit } = useSend({ readHold: (name, wait) => holds.send(name, wait), reports: () => false, panes: () => panes.value, shown: () => onScreen.value, report })
      const free = useFreeListening({
        destination: () => spokenTo.value,
        listen: (said) => {
          if (refused) {
            return Promise.reject({ code: refused })
          }
          const open = { said }
          const ended = new Promise((resolve, reject) => Object.assign(open, { resolve, reject }))
          sessions.push(open)
          if (!lateReady) {
            said.ready()
          }
          return ended
        },
        halt: async (over) => {
          events.push(['stop', over])
          sessions.at(-1)?.resolve('stopped')
        },
        hush: (milliseconds) => {
          events.push(['hush', milliseconds])
          return holds.hush(milliseconds)
        },
        watchAway: (left) => {
          away.push(left)
          return () => away.splice(away.indexOf(left), 1)
        },
        play: async (name, hush) => {
          if (!silent.includes(name) && (await hush?.(SOUND_MS)) !== false) {
            events.push(['play', name])
          }
        },
        rest: async () => events.push(['rest']),
        accept: dictation.accept,
        hear: dictation.hear,
        abandon: dictation.abandon,
        typed: dictation.hasTyped,
        submit,
        panes: () => panes.value,
        shown: () => onScreen.value,
        idOf: (name) => draftId('m1', name),
        kindOf: (name) => tabNamed(name)?.kind,
        waits: (name) => tabNamed(name)?.state?.name === 'waiting',
        busy: () => dictating.value,
        keptFor: dictation.keptFor,
        report
      })
      return { free, dictation }
    })
  }

  const { free, dictation } = make()
  const say = async (text) => {
    sessions.at(-1).said.sentence(text)
    await flush()
  }
  const played = () => events.filter(([name]) => name === 'play').map(([, sound]) => sound)
  const count = (kind) => events.filter(([name]) => name === kind).length
  const enters = () => count('enter')
  const rests = () => count('rest')
  const inserts = () => events.filter(([name]) => name === 'insert').map(([, text]) => text)
  return { spokenTo, events, page, onScreen, dictating, listing, session, panes, sessions, away, reports, holds, free, dictation, make, say, played, enters, rests, inserts }
}

async function listening(options) {
  const run = setup(options)
  run.free.start('tab-1')
  await flush()
  return run
}

const waitingNow = (run) => (run.session.tabs[0].state = { name: 'waiting' })
const goesOn = async (run) => {
  run.session.tabs[0].state = null
  await flush()
}

function held() {
  let release = null
  const read = new Promise((resolve) => (release = resolve))
  return { read: () => read, release: (value = '') => release(value) }
}

beforeEach(() => vi.useFakeTimers())
afterEach(async () => {
  scopes.splice(0).forEach((scope) => scope.stop())
  await vi.advanceTimersByTimeAsync(SEND_WAIT_MS * 3)
  keepDraft(ID, '')
  vi.useRealTimers()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('free listening on a tab', () => {
  it('sends each sentence by itself and goes on listening', async () => {
    const run = await listening()
    expect([run.free.awake.value, run.free.phase.value, run.played()]).toEqual(['tab-1', 'listening', ['start']])
    await run.say('run the tests')
    await run.say('and the lint')
    expect([run.inserts(), run.enters()]).toEqual([['run the tests', 'and the lint'], 2])
    expect(run.played()).toEqual(['start', 'sent', 'sent'])
    expect([run.free.phase.value, run.sessions.length, draftOf(ID)]).toEqual(['listening', 1, ''])
  })

  it('stops when the words would go somewhere else', async () => {
    const run = await listening()
    run.spokenTo.value = 'server https://other.example.test'
    await flush()
    expect([run.free.awake.value, run.free.phase.value, run.events.filter(([name]) => name === 'stop').at(-1)]).toEqual(['', 'off', ['stop', true]])
  })

  it('makes a sentence that arrives during a send wait its turn', async () => {
    const run = await listening()
    const state = held()
    run.holds.send = state.read
    await run.say('run the tests')
    await run.say('and the lint')
    expect([run.inserts(), run.enters(), run.free.sending.value]).toEqual([['run the tests'], 0, true])
    run.holds.send = async () => ''
    state.release()
    await flush()
    expect([run.inserts(), run.enters(), run.free.sending.value]).toEqual([['run the tests', 'and the lint'], 2, false])
  })

  it('is no longer sending when the Enter fails', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const run = await listening()
    run.panes.value['tab-1'].submit = () => {
      throw new Error('gone')
    }
    await run.say('run the tests')
    expect(run.free.sending.value).toBe(false)
  })

  it('waits for the input to be empty again before the next sentence', async () => {
    const run = await listening()
    const pane = run.panes.value['tab-1']
    pane.submit = () => {
      run.events.push(['enter'])
      pane.sendable = false
      pane.typedAlready = 'text'
      return true
    }
    await run.say('run the tests')
    await run.say('and the lint')
    expect(run.inserts()).toEqual(['run the tests'])
    pane.typedAlready = ''
    await vi.advanceTimersByTimeAsync(REDRAW_WAIT_MS)
    expect([run.inserts(), run.enters()]).toEqual([['run the tests', 'and the lint'], 2])
  })

  it('leaves nothing in the prompt when the words end with « annule »', async () => {
    const run = await listening()
    await run.say('efface tout, annule')
    expect([run.inserts(), run.enters(), draftOf(ID), run.played()]).toEqual([[], 0, '', ['start', 'cancelled']])
  })

  it('shows in grey what is heard so far', async () => {
    const run = await listening()
    run.sessions.at(-1).said.partial('run the')
    expect(run.panes.value['tab-1'].shown).toBe('run the')
    await run.say('run the tests')
    expect(run.panes.value['tab-1'].shown).toBe('')
  })

  it('says when the words are being written', async () => {
    const run = await listening()
    run.sessions.at(-1).said.transcribing(true)
    expect(run.free.transcribing.value).toBe(true)
    run.sessions.at(-1).said.transcribing(false)
    expect(run.free.transcribing.value).toBe(false)
  })

  it('has no idle limit', async () => {
    const run = await listening()
    await vi.advanceTimersByTimeAsync(31 * 60 * 1000)
    expect([run.free.awake.value, run.free.phase.value, run.played()]).toEqual(['tab-1', 'listening', ['start']])
  })

  it('drops what is being said when he stops it, without a sound', async () => {
    const run = await listening()
    const former = run.sessions.at(-1).said
    run.free.end()
    former.sentence('run the tests')
    await flush()
    expect([run.free.awake.value, run.free.phase.value, run.inserts(), draftOf(ID), run.played()]).toEqual(['', 'off', [], '', ['start']])
    expect(run.events).toContainEqual(['stop', true])
    expect(run.rests()).toBe(1)
  })

  it('drops the sentences still waiting their turn when he stops it', async () => {
    const run = await listening()
    const state = held()
    run.holds.send = state.read
    await run.say('run the tests')
    await run.say('and the lint')
    run.free.end()
    state.release()
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.inserts(), run.enters(), run.free.sending.value]).toEqual([['run the tests'], 0, false])
  })

  it('listens on one tab only, and keeps the sound output awake for the next one', async () => {
    const run = await listening()
    const other = run.make()
    other.free.start('tab-2')
    await flush()
    expect([run.free.awake.value, other.free.awake.value, run.rests()]).toEqual(['', 'tab-2', 0])
  })
})

describe('when the microphone is closed', () => {
  it('pauses while another tab or a dialog is in front, and comes back without a sound', async () => {
    const run = await listening()
    run.onScreen.value = draftId('m1', 'tab-2')
    await flush()
    expect([run.free.phase.value, run.events.at(-1), run.free.awake.value]).toEqual(['paused', ['stop', false], 'tab-1'])
    run.onScreen.value = ''
    await flush()
    run.onScreen.value = ID
    await flush()
    expect([run.free.phase.value, run.sessions.length, run.played()]).toEqual(['listening', 2, ['start']])
  })

  it('pauses while the agent waits for an answer, and goes on after it', async () => {
    const run = await listening()
    waitingNow(run)
    await flush()
    expect([run.free.phase.value, run.events.at(-1), run.played()]).toEqual(['paused', ['stop', false], ['start']])
    await goesOn(run)
    expect([run.free.phase.value, run.sessions.length, run.played()]).toEqual(['listening', 2, ['start']])
  })

  it('says a sentence is lost when the agent asks while it is written', async () => {
    const run = await listening()
    run.sessions.at(-1).said.transcribing(true)
    waitingNow(run)
    await flush()
    expect([run.reports.at(-1), run.played().at(-1), run.free.transcribing.value]).toEqual(['listening.unsentWaiting', 'unsent', false])
  })

  it('does not open over a dictation of another tab that is still being written', async () => {
    const run = await listening()
    run.onScreen.value = draftId('m1', 'tab-2')
    await flush()
    run.dictating.value = true
    run.onScreen.value = ID
    await flush()
    expect([run.free.phase.value, run.sessions.length]).toEqual(['paused', 1])
    run.dictating.value = false
    await flush()
    expect([run.free.phase.value, run.sessions.length]).toEqual(['listening', 2])
  })

  it('starts closed on a tab that waits', async () => {
    const run = setup()
    waitingNow(run)
    run.free.start('tab-1')
    await flush()
    expect([run.free.awake.value, run.free.phase.value, run.sessions.length]).toEqual(['tab-1', 'paused', 0])
    await goesOn(run)
    expect([run.free.phase.value, run.played()]).toEqual(['listening', ['start']])
  })
})

describe('what an Enter of free listening may send', () => {
  it('drops a sentence that ends while the agent waits', async () => {
    const run = await listening()
    waitingNow(run)
    await run.say('yes')
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.inserts(), run.enters(), draftOf(ID), run.reports.at(-1)]).toEqual([[], 0, '', 'listening.unsentWaiting'])
    expect(run.played().at(-1)).toBe('unsent')
  })

  it('never answers a question that came while the words were sent', async () => {
    const run = await listening()
    const state = held()
    run.holds.deliver = state.read
    await run.say('yes')
    waitingNow(run)
    state.release('waiting')
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.inserts(), run.enters(), draftOf(ID), run.reports.at(-1)]).toEqual([[], 0, 'yes', 'listening.unsentWaiting'])
  })

  it('keeps the words while the connection is lost, and never sends them with later ones', async () => {
    const run = await listening()
    const pane = run.panes.value['tab-1']
    pane.ready = false
    pane.attached = false
    await run.say('run the tests')
    expect([run.enters(), run.reports.at(-1), draftOf(ID)]).toEqual([0, 'listening.unsent', 'run the tests'])
    pane.ready = true
    pane.attached = true
    await run.say('and the lint')
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.inserts(), run.enters(), draftOf(ID), run.played().at(-1)]).toEqual([[], 0, 'run the tests and the lint', 'unsent'])
  })

  it.each([
    ['the prompt has left the screen', (pane) => (pane.typedAlready = 'hidden')],
    ['the pane does not take them', (pane) => (pane.insert = () => false)]
  ])('keeps the words with a notice when %s', async (_, hide) => {
    const run = await listening()
    hide(run.panes.value['tab-1'])
    await run.say('run the tests')
    expect([run.enters(), draftOf(ID), run.dictation.keptFor('tab-1'), run.reports.at(-1), run.played().at(-1)]).toEqual([0, 'run the tests', 'prompt', 'listening.unsentKept', 'unsent'])
  })

  it('presses no Enter for an older text when the new one is not pasted', async () => {
    const run = await listening()
    const pane = run.panes.value['tab-1']
    pane.sendable = true
    pane.insert = () => false
    await run.say('and the lint')
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.enters(), run.played().at(-1)]).toEqual([0, 'unsent'])
  })

  it('pastes nothing over an input that already holds text or is in shell mode', async () => {
    const run = await listening()
    run.panes.value['tab-1'].typedAlready = 'text'
    await run.say('run the tests')
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.inserts(), run.enters(), run.dictation.keptFor('tab-1'), run.played().at(-1)]).toEqual([[], 0, 'typed', 'unsent'])
  })

  it.each(['!rm -rf build', '/clear'])('never sends words that start like a command: %s', async (words) => {
    const run = await listening()
    await run.say(words)
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.inserts(), run.enters(), draftOf(ID), run.reports.at(-1)]).toEqual([[], 0, words, 'listening.unsentKept'])
  })

  it('neither pastes nor sends when the state of the agent cannot be read', async () => {
    const run = await listening()
    run.holds.deliver = async () => 'unread'
    await run.say('run the tests')
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.inserts(), run.enters(), draftOf(ID), run.reports.at(-1)]).toEqual([[], 0, 'run the tests', 'listening.unsentKept'])
  })

  it('presses no Enter when the state cannot be read just before it', async () => {
    const run = await listening()
    run.holds.send = async () => 'unread'
    await run.say('run the tests')
    expect([run.inserts(), run.enters(), run.reports.at(-1)]).toEqual([['run the tests'], 0, 'listening.unsentPasted'])
  })

  it('presses no Enter once something is typed while the state is read', async () => {
    const run = await listening()
    const state = held()
    run.holds.send = state.read
    await run.say('run the tests')
    run.panes.value['tab-1'].keys = 1
    state.release()
    await flush()
    expect([run.enters(), run.reports.at(-1)]).toEqual([0, 'listening.unsentPasted'])
  })

  it('presses no Enter once the pasted words are corrected before they are seen', async () => {
    const run = await listening()
    const pane = run.panes.value['tab-1']
    pane.insert = (text) => run.events.push(['insert', text]) > 0
    await run.say('run the tests')
    pane.keys = 1
    pane.sendable = true
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.enters(), run.reports.at(-1)]).toEqual([0, 'listening.unsentPasted'])
  })

  it('does not send from a tab that was left while the state is read', async () => {
    const run = await listening()
    const state = held()
    run.holds.send = state.read
    await run.say('run the tests')
    run.onScreen.value = draftId('m1', 'tab-2')
    await flush()
    state.release()
    await flush()
    expect([run.enters(), run.free.phase.value]).toEqual([0, 'paused'])
  })

  it('presses no Enter when it is turned off while the state is read', async () => {
    const run = await listening()
    const state = held()
    run.holds.send = state.read
    await run.say('run the tests')
    run.free.end()
    state.release()
    await flush()
    expect([run.enters(), run.free.sending.value]).toEqual([0, false])
  })

  it('pastes nothing when it is turned off before the words are pasted', async () => {
    const run = await listening()
    const state = held()
    run.holds.deliver = state.read
    await run.say('run the tests')
    run.free.end()
    state.release()
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.inserts(), run.enters(), run.dictation.keptFor('tab-1')]).toEqual([[], 0, 'unsent'])
  })

  it('says so when the words are discarded while they wait', async () => {
    const run = await listening()
    const state = held()
    run.holds.deliver = state.read
    await run.say('run the tests')
    run.dictation.discard('tab-1')
    state.release()
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.inserts(), run.enters(), run.played()]).toEqual([[], 0, ['start', 'cancelled']])
  })

  it('waits for a state that takes long to read', async () => {
    const run = await listening()
    const readIn = (ms) => (name, wait = 3000) => within(new Promise((resolve) => setTimeout(() => resolve(''), ms)), wait, 'unread')
    run.holds.deliver = readIn(5000)
    run.holds.send = readIn(5000)
    await run.say('run the tests')
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS * 2)
    expect([run.inserts(), run.enters(), run.played().at(-1)]).toEqual([['run the tests'], 1, 'sent'])
  })
})

describe('what ends free listening', () => {
  const ending = (run) => [run.free.awake.value, run.reports.at(-1), run.played().at(-1)]

  it('ends when Drover is hidden', async () => {
    const run = await listening()
    run.page.hide()
    await flush()
    expect(ending(run)).toEqual(['', 'listening.left', 'ended'])
  })

  it('ends when Drover is hidden while the microphone is paused', async () => {
    const run = await listening()
    run.onScreen.value = ''
    await flush()
    run.page.hide()
    await flush()
    expect(ending(run)).toEqual(['', 'listening.left', 'ended'])
  })

  it('ends when the window is minimised, and watches it only while on', async () => {
    const run = setup()
    expect(run.away).toHaveLength(0)
    run.free.start('tab-1')
    await flush()
    expect(run.away).toHaveLength(1)
    run.away[0]()
    await flush()
    expect([...ending(run), run.away.length]).toEqual(['', 'listening.left', 'ended', 0])
  })

  it('ends when Drover was hidden while the microphone was asked', async () => {
    const run = await listening({ lateReady: true })
    run.page.hide()
    expect(run.free.awake.value).toBe('tab-1')
    run.sessions[0].said.ready()
    await flush()
    expect(ending(run)).toEqual(['', 'listening.left', 'ended'])
  })

  it.each([
    ['left', 'listening.left'],
    ['stopped', undefined]
  ])('ends with a sound when the phone says %s', async (answer, reason) => {
    const run = await listening()
    run.reports.length = 0
    run.sessions.at(-1).resolve(answer)
    await flush()
    expect([run.free.awake.value, run.reports.filter(Boolean).at(-1), run.played().at(-1)]).toEqual(['', reason, 'ended'])
  })

  it('ends when the tab runs something else than an agent Drover starts', async () => {
    const run = await listening()
    run.session.tabs[0].kind = 'bash'
    await flush()
    expect(ending(run)).toEqual(['', 'listening.agent', 'ended'])
  })

  it.each([
    ['voice_key_refused', 'errors.voice_key_refused'],
    ['voice_paused', 'errors.voice_paused'],
    ['microphone_unavailable', 'errors.microphone_unavailable'],
    ['dictation_denied', 'errors.microphone_denied'],
    ['dictation_failed', 'listening.failed']
  ])('ends at once, with the reason, on %s', async (code, reason) => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const run = await listening({ refused: code })
    expect(ending(run)).toEqual(['', reason, 'ended'])
  })

  it('goes on after one failure and ends at the second in a row', async () => {
    const run = await listening()
    const said = run.sessions.at(-1).said
    said.failed('voice_unreachable')
    await flush()
    expect([run.free.awake.value, run.reports.at(-1), run.played().at(-1)]).toEqual(['tab-1', 'errors.voice_unreachable', 'unsent'])
    await run.say('run the tests')
    said.failed('voice_unreachable')
    await flush()
    expect(run.free.awake.value).toBe('tab-1')
    said.failed('voice_unreachable')
    await flush()
    expect(ending(run)).toEqual(['', 'listening.failed', 'ended'])
  })

  it('leaves a newer listening alone when an old one becomes ready late', async () => {
    const run = await listening({ lateReady: true })
    const former = run.sessions[0].said
    run.free.end()
    run.free.start('tab-1')
    await flush()
    const before = run.events.filter(([name]) => name === 'stop').length
    former.ready()
    await flush()
    expect([run.sessions.length, run.events.filter(([name]) => name === 'stop').length - before, run.played()]).toEqual([2, 0, []])
  })
})

describe('the sounds of free listening', () => {
  const sounds = (run) => run.events.filter(([name]) => name === 'hush' || name === 'play')

  it('deafens the microphone for the length of each sound before it plays it', async () => {
    const run = await listening()
    await run.say('run the tests')
    const hush = ['hush', SOUND_MS]
    expect(sounds(run)).toEqual([hush, ['play', 'start'], hush, ['play', 'sent']])
  })

  it('plays nothing when the microphone could not be deafened', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const run = setup()
    run.holds.hush = async () => Promise.reject(new Error('no'))
    run.free.start('tab-1')
    await flush()
    await run.say('run the tests')
    expect([run.played(), run.enters()]).toEqual([[], 1])
  })

  it('leaves the microphone alone for a sound that is turned off', async () => {
    const run = await listening({ silent: ['start', 'sent'] })
    await run.say('run the tests')
    expect(sounds(run)).toEqual([])
  })
})

describe('what is kept of the first confirmation', () => {
  const store = (kept = {}) => ({
    kept,
    getItem: (key) => kept[key] ?? null,
    setItem: (key, value) => (kept[key] = value),
    removeItem: (key) => delete kept[key]
  })

  it('asks once for a destination, and again when the words would go elsewhere', () => {
    const storage = store()
    const phone = listeningDestination('')
    const server = listeningDestination('voice.example.test')
    expect(readListeningAsked(phone, storage)).toBe(false)
    writeListeningAsked(phone, storage)
    expect([readListeningAsked(phone, storage), readListeningAsked(server, storage)]).toEqual([true, false])
    writeListeningAsked(server, storage)
    expect([readListeningAsked(server, storage), readListeningAsked(listeningDestination('other.example.test'), storage)]).toEqual([true, false])
  })

  it('forgets the keyword kept by an earlier version', () => {
    const storage = store({ 'drover.keyword': 'majordome' })
    forgetFormerListening(storage)
    expect(storage.kept).toEqual({})
  })
})
