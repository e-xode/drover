import { effectScope, reactive, ref } from 'vue'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { draftId, draftOf, keepDraft } from '../../src/shared/prompt'
import { within } from '../../src/shared/within'
import { useDictation } from '../../src/shared/useDictation'
import { IDLE_MS, SEND_WAIT_MS, useHandsFree } from '../../src/shared/useHandsFree'
import { useSend } from '../../src/shared/useSend'

const ID = draftId('m1', 'tab-1')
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
    edits() {
      return pane.keys
    },
    input() {
      return pane.typedAlready || 'empty'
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

function setup({ lateReady = false, lateRecording = false, refused = '' } = {}) {
  const events = []
  const page = fakePage()
  vi.stubGlobal('document', page)
  const onScreen = ref(ID)
  const listing = ref({ state: 'ok' })
  const session = reactive({ name: 'api', tabs: [{ tmuxName: 'tab-1', kind: 'claude', state: null }, { tmuxName: 'tab-2', kind: 'claude', state: null }] })
  const panes = ref({ 'tab-1': fakePane(events), 'tab-2': fakePane(events) })
  const watchers = []
  const away = []
  const spoken = []
  const reports = []
  const starting = []
  let live = false
  const tabNamed = (name) => session.tabs.find((tab) => tab.tmuxName === name)
  const readHold = async (name) => (tabNamed(name)?.state?.name === 'waiting' ? 'waiting' : '')
  const report = (key) => reports.push(key)
  const holds = { deliver: readHold, send: readHold }

  function make() {
    const scope = effectScope()
    scopes.push(scope)
    return scope.run(() => {
      const dictation = useDictation({
        dictate: (events) => {
          if (refused) {
            return Promise.reject({ code: refused })
          }
          const heard = new Promise((resolve) => spoken.push(resolve))
          live = false
          const begin = () => {
            live = true
            events.recording()
          }
          if (lateRecording) {
            starting.push(begin)
          } else {
            begin()
          }
          return heard
        },
        halt: async () => {},
        drop: async () => live && spoken.at(-1)(null),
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
      const { submit } = useSend({ readHold: (name, wait) => holds.send(name, wait), reports: () => false, panes: () => panes.value, shown: () => (dictation.listening.value ? '' : onScreen.value), report })
      const handsFree = useHandsFree({
        watchKeyword: (keyword, { ready }) => {
          const watcher = { keyword }
          watchers.push(watcher)
          watcher.ready = ready
          if (!lateReady) {
            ready()
          }
          return new Promise((resolve, reject) => Object.assign(watcher, { resolve, reject }))
        },
        stopKeyword: async (forget) => {
          events.push(['stop', forget])
          watchers.at(-1)?.resolve(false)
        },
        watchAway: (left) => {
          away.push(left)
          return () => away.splice(away.indexOf(left), 1)
        },
        keyword: () => 'ok majordome',
        play: async (name) => events.push(['play', name]),
        rest: async () => events.push(['rest']),
        discard: dictation.discard,
        abandon: dictation.abandon,
        typed: dictation.hasTyped,
        listen: dictation.listen,
        cancel: dictation.cancel,
        submit,
        panes: () => panes.value,
        shown: () => onScreen.value,
        idOf: (name) => draftId('m1', name),
        kindOf: (name) => tabNamed(name)?.kind,
        waits: (name) => tabNamed(name)?.state?.name === 'waiting',
        keptFor: dictation.keptFor,
        report
      })
      return { handsFree, dictation }
    })
  }

  const { handsFree, dictation } = make()
  const hear = async () => {
    watchers.at(-1).resolve(true)
    await flush()
  }
  const say = async (text) => {
    spoken.at(-1)(text)
    await flush()
  }
  const played = () => events.filter(([name]) => name === 'play').map(([, sound]) => sound)
  const enters = () => events.filter(([name]) => name === 'enter').length
  const stops = () => events.filter(([name]) => name === 'stop').length
  const rests = () => events.filter(([name]) => name === 'rest').length
  const inserts = () => events.filter(([name]) => name === 'insert').map(([, text]) => text)
  return { events, page, onScreen, listing, session, panes, watchers, away, spoken, reports, starting, holds, handsFree, dictation, make, hear, say, played, enters, stops, rests, inserts }
}

beforeEach(() => vi.useFakeTimers())
afterEach(async () => {
  scopes.splice(0).forEach((scope) => scope.stop())
  await flush()
  keepDraft(ID, '')
  vi.useRealTimers()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('hands-free on a tab', () => {
  it('sends what follows the keyword with one Enter, then listens again', async () => {
    const run = setup()
    run.handsFree.start('tab-1')
    await flush()
    expect([run.handsFree.awake.value, run.handsFree.phase.value, run.watchers.length]).toEqual(['tab-1', 'waiting', 1])
    await run.hear()
    expect(run.handsFree.phase.value).toBe('dictating')
    await run.say('run the tests')
    expect(run.events.filter(([name]) => ['insert', 'enter', 'play'].includes(name))).toEqual([['play', 'heard'], ['insert', 'run the tests'], ['enter'], ['play', 'sent']])
    expect([run.handsFree.phase.value, run.watchers.length]).toEqual(['waiting', 2])
  })

  it('leaves nothing in the prompt when the words end with « annule »', async () => {
    const run = setup()
    run.handsFree.start('tab-1')
    await flush()
    await run.hear()
    await run.say('efface tout, annule')
    expect(run.events.some(([name]) => name === 'insert' || name === 'enter')).toBe(false)
    expect(draftOf(ID)).toBe('')
    expect(run.played()).toEqual(['heard', 'cancelled'])
  })

  it('says it was dropped when nothing was said', async () => {
    const run = setup()
    run.handsFree.start('tab-1')
    await flush()
    await run.hear()
    await run.say(null)
    expect([run.enters(), run.played().at(-1)]).toEqual([0, 'cancelled'])
  })

  it('does not listen to a tab that waits for an answer', async () => {
    const run = setup()
    run.handsFree.start('tab-1')
    await flush()
    run.session.tabs[0].state = { name: 'waiting' }
    await run.hear()
    expect([run.spoken.length, run.played(), run.reports.at(-1)]).toEqual([0, ['unsent'], 'handsFree.unsentWaiting'])
  })

  it('never answers a question that came while the words were said', async () => {
    const run = setup()
    run.handsFree.start('tab-1')
    await flush()
    await run.hear()
    run.session.tabs[0].state = { name: 'waiting' }
    await run.say('yes')
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.enters(), run.played(), run.reports.at(-1)]).toEqual([0, ['heard', 'unsent'], 'handsFree.unsentWaiting'])
    expect(draftOf(ID)).toBe('yes')
  })

  it('says it could not send when the connection is lost', async () => {
    const run = setup()
    run.handsFree.start('tab-1')
    await flush()
    run.panes.value['tab-1'].ready = false
    await run.hear()
    expect([run.spoken.length, run.played(), run.reports.at(-1)]).toEqual([0, ['unsent'], 'handsFree.unsent'])
  })

  it('keeps the words and says so when the prompt cannot take them', async () => {
    const run = setup()
    run.handsFree.start('tab-1')
    await flush()
    await run.hear()
    run.panes.value['tab-1'].insert = () => false
    await run.say('run the tests')
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.enters(), run.played().at(-1), run.reports.at(-1)]).toEqual([0, 'unsent', 'handsFree.unsentKept'])
    expect(draftOf(ID)).toBe('run the tests')
  })

  it('presses no Enter for an older text when the new one is not pasted', async () => {
    const run = setup()
    const pane = run.panes.value['tab-1']
    pane.sendable = true
    pane.insert = () => false
    run.handsFree.start('tab-1')
    await flush()
    await run.hear()
    await run.say('and the lint')
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.enters(), run.played().at(-1)]).toEqual([0, 'unsent'])
  })

  it('pauses while another tab or a dialog is in front, and comes back', async () => {
    const run = setup()
    run.handsFree.start('tab-1')
    await flush()
    run.onScreen.value = draftId('m1', 'tab-2')
    await flush()
    expect([run.handsFree.phase.value, run.events.at(-1), run.handsFree.awake.value]).toEqual(['paused', ['stop', false], 'tab-1'])
    run.onScreen.value = ''
    await flush()
    run.onScreen.value = ID
    await flush()
    expect([run.handsFree.phase.value, run.watchers.length]).toEqual(['waiting', 2])
  })

  it('does not send from a tab that was left while the words were said', async () => {
    const run = setup()
    run.handsFree.start('tab-1')
    await flush()
    await run.hear()
    run.onScreen.value = draftId('m1', 'tab-2')
    await flush()
    await run.say('run the tests')
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect(run.enters()).toBe(0)
    expect(run.handsFree.phase.value).toBe('paused')
  })

  it('stops after half an hour without the keyword', async () => {
    const run = setup()
    run.handsFree.start('tab-1')
    await flush()
    await vi.advanceTimersByTimeAsync(IDLE_MS)
    expect([run.handsFree.awake.value, run.handsFree.phase.value, run.reports.at(-1), run.played()]).toEqual(['', 'off', 'handsFree.idle', ['ended']])
    expect(run.events).toContainEqual(['stop', true])
  })

  it('stops when Drover is left', async () => {
    const run = setup()
    run.handsFree.start('tab-1')
    await flush()
    run.page.hide()
    expect([run.handsFree.awake.value, run.reports.at(-1)]).toEqual(['', 'handsFree.left'])
  })

  it('stops when the window is minimised, and watches it only while on', async () => {
    const run = setup()
    expect(run.away).toHaveLength(0)
    run.handsFree.start('tab-1')
    await flush()
    expect(run.away).toHaveLength(1)
    run.away[0]()
    expect([run.handsFree.awake.value, run.reports.at(-1), run.away.length]).toEqual(['', 'handsFree.left', 0])
  })

  it.each(['voice_key_refused', 'voice_paused', 'voice_key_missing'])('ends at once, with the reason, on %s', async (code) => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const run = setup({ refused: code })
    run.handsFree.start('tab-1')
    await flush()
    await run.hear()
    expect([run.handsFree.awake.value, run.reports.at(-1), run.played(), run.watchers.length]).toEqual(['', `errors.${code}`, ['ended'], 1])
  })

  it('stops when the tab runs something else than an agent Drover starts', async () => {
    const run = setup()
    run.handsFree.start('tab-1')
    await flush()
    run.session.tabs[0].kind = 'bash'
    await flush()
    expect([run.handsFree.awake.value, run.reports.at(-1)]).toEqual(['', 'handsFree.agent'])
  })

  it('stops with the reason the detector gives', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const run = setup()
    run.handsFree.start('tab-1')
    await flush()
    run.watchers.at(-1).reject({ code: 'keyword_model' })
    await flush()
    expect([run.handsFree.awake.value, run.reports.at(-1)]).toEqual(['', 'errors.keyword_model'])
  })

  it('gives up when the speech service fails twice in a row', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const run = setup()
    run.handsFree.start('tab-1')
    await flush()
    for (let turn = 0; turn < 2; turn += 1) {
      await run.hear()
      run.spoken.at(-1)(Promise.reject({ code: 'dictation_failed' }))
      await flush()
    }
    expect([run.handsFree.awake.value, run.reports.at(-1)]).toEqual(['', 'handsFree.failed'])
  })

  it('listens to one tab only', async () => {
    const run = setup()
    const other = run.make()
    run.handsFree.start('tab-1')
    await flush()
    other.handsFree.start('tab-2')
    await flush()
    expect([run.handsFree.awake.value, other.handsFree.awake.value]).toEqual(['', 'tab-2'])
  })

  it('drops the words being said when it is turned off', async () => {
    const run = setup()
    run.handsFree.start('tab-1')
    await flush()
    await run.hear()
    run.handsFree.end()
    await flush()
    expect([run.enters(), draftOf(ID), run.dictation.listening.value]).toEqual([0, '', false])
  })
})

function held() {
  let release = null
  const read = new Promise((resolve) => (release = resolve))
  return { read: () => read, release: (value = '') => release(value) }
}

async function dictating(options) {
  const run = setup(options)
  run.handsFree.start('tab-1')
  await flush()
  await run.hear()
  return run
}

describe('turning hands-free off while it sends', () => {
  it('presses no Enter when it is turned off before the words are pasted', async () => {
    const run = await dictating()
    const state = held()
    run.holds.deliver = state.read
    await run.say('run the tests')
    run.handsFree.end()
    state.release()
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.inserts(), run.enters(), run.dictation.keptFor('tab-1')]).toEqual([[], 0, 'unsent'])
  })

  it('presses no Enter when Drover is left while the paste is not yet seen', async () => {
    const run = await dictating()
    const pane = run.panes.value['tab-1']
    pane.insert = (text) => run.events.push(['insert', text]) > 0
    await run.say('run the tests')
    run.page.hide()
    pane.sendable = true
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect(run.enters()).toBe(0)
  })

  it('presses no Enter once the pasted words are being corrected, before they are seen', async () => {
    const run = await dictating()
    const pane = run.panes.value['tab-1']
    pane.insert = (text) => run.events.push(['insert', text]) > 0
    await run.say('run the tests')
    pane.keys = 1
    pane.sendable = true
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.enters(), run.reports.at(-1)]).toEqual([0, 'handsFree.unsentPasted'])
  })

  it('presses no Enter once something is typed while the state of the agent is read', async () => {
    const run = await dictating()
    const state = held()
    run.holds.send = state.read
    await run.say('run the tests')
    run.panes.value['tab-1'].keys = 1
    state.release()
    await flush()
    expect([run.enters(), run.reports.at(-1)]).toEqual([0, 'handsFree.unsentPasted'])
  })

  it('presses no Enter when it is turned off while the state of the agent is read', async () => {
    const run = await dictating()
    const state = held()
    run.holds.send = state.read
    await run.say('run the tests')
    run.handsFree.end()
    state.release()
    await flush()
    expect(run.enters()).toBe(0)
  })

  it('drops the words when it is turned off before the recording has begun', async () => {
    const run = await dictating({ lateRecording: true })
    run.handsFree.end()
    run.starting.at(-1)()
    await flush()
    await run.say('run the tests')
    expect([run.inserts(), run.enters(), draftOf(ID), run.dictation.listening.value, run.played()]).toEqual([[], 0, '', false, []])
  })

  it('keeps nothing of a cancelled dictation whose words come all the same', async () => {
    const run = setup({ lateRecording: true })
    const heard = run.dictation.listen('tab-1')
    run.dictation.cancel()
    await run.say('run the tests')
    expect([await heard, run.inserts(), draftOf(ID)]).toEqual(['cancelled', [], ''])
  })
})

describe('what an Enter of hands-free may send', () => {
  it('drops its own unsent words before it listens again', async () => {
    const run = await dictating()
    const pane = run.panes.value['tab-1']
    const insert = pane.insert
    pane.insert = () => false
    await run.say('run the tests')
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    pane.insert = insert
    await run.hear()
    await run.say('and the lint')
    expect([run.inserts(), run.enters(), draftOf(ID)]).toEqual([['and the lint'], 1, ''])
  })

  it('does not listen over a dictation it did not make', async () => {
    const run = setup()
    run.panes.value['tab-1'].insert = () => false
    keepDraft(ID, 'older words')
    run.handsFree.start('tab-1')
    await flush()
    await run.hear()
    expect([run.spoken.length, run.played(), run.reports.at(-1), draftOf(ID)]).toEqual([0, ['unsent'], 'handsFree.unsentDraft', 'older words'])
  })

  it.each([
    ['text', 'handsFree.unsentTyped'],
    ['hidden', 'handsFree.unsentHidden']
  ])('does not listen when the agent input is %s', async (input, reason) => {
    const run = setup()
    run.panes.value['tab-1'].typedAlready = input
    run.handsFree.start('tab-1')
    await flush()
    await run.hear()
    expect([run.spoken.length, run.played(), run.reports.at(-1)]).toEqual([0, ['unsent'], reason])
  })

  it('pastes nothing after text typed while the words were said', async () => {
    const run = await dictating()
    run.panes.value['tab-1'].typedAlready = 'text'
    await run.say('run the tests')
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.inserts(), run.enters(), run.dictation.keptFor('tab-1'), run.reports.at(-1)]).toEqual([[], 0, 'typed', 'handsFree.unsentKept'])
  })

  it('sends nothing older when the words are discarded while they wait', async () => {
    const run = await dictating()
    run.panes.value['tab-1'].sendable = true
    const state = held()
    run.holds.deliver = state.read
    await run.say('run the tests')
    run.dictation.discard('tab-1')
    state.release()
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.inserts(), run.enters(), run.played()]).toEqual([[], 0, ['heard', 'cancelled']])
  })

  it('neither pastes nor sends when the state of the agent cannot be read', async () => {
    const run = await dictating()
    run.holds.deliver = async () => 'unread'
    await run.say('run the tests')
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.inserts(), run.enters(), draftOf(ID), run.reports.at(-1)]).toEqual([[], 0, 'run the tests', 'handsFree.unsentKept'])
  })

  it('presses no Enter when the state cannot be read just before it', async () => {
    const run = await dictating()
    run.holds.send = async () => 'unread'
    await run.say('run the tests')
    expect([run.inserts(), run.enters(), run.reports.at(-1)]).toEqual([['run the tests'], 0, 'handsFree.unsentPasted'])
  })
})

describe('a keyword watch that starts late', () => {
  it('is stopped when the mode was turned off meanwhile', async () => {
    const run = setup({ lateReady: true })
    run.handsFree.start('tab-1')
    await flush()
    run.handsFree.end()
    const before = run.stops()
    run.watchers[0].ready()
    await flush()
    expect([run.stops() - before, run.events.filter(([name]) => name === 'stop').at(-1)]).toEqual([1, ['stop', true]])
  })

  it('leaves a newer watch alone', async () => {
    const run = setup({ lateReady: true })
    run.handsFree.start('tab-1')
    await flush()
    run.handsFree.start('tab-1')
    await flush()
    const before = run.stops()
    run.watchers[0].ready()
    await flush()
    expect([run.watchers.length, run.stops() - before]).toEqual([2, 0])
  })

  it('stops when Drover is no longer on screen', async () => {
    const run = setup({ lateReady: true })
    run.handsFree.start('tab-1')
    await flush()
    run.page.hide()
    run.watchers[0].ready()
    await flush()
    expect([run.handsFree.awake.value, run.reports.at(-1)]).toEqual(['', 'handsFree.left'])
  })
})

describe('the sound output of hands-free', () => {
  it('is put to rest when the mode ends, not when it starts anew', async () => {
    const run = setup()
    run.handsFree.start('tab-1')
    await flush()
    run.handsFree.start('tab-1')
    await flush()
    expect(run.rests()).toBe(0)
    run.handsFree.end()
    expect(run.rests()).toBe(1)
  })

  it('stays awake when another tab takes the mode over', async () => {
    const run = setup()
    const other = run.make()
    run.handsFree.start('tab-1')
    await flush()
    other.handsFree.start('tab-2')
    await flush()
    expect(run.rests()).toBe(0)
  })
})

const readIn = (ms) => (name, wait = 3000) => within(new Promise((resolve) => setTimeout(() => resolve(''), ms)), wait, 'unread')

describe('a state that takes long to read', () => {
  it('is waited for before the words are pasted and before Enter', async () => {
    const run = await dictating()
    run.holds.deliver = readIn(5000)
    run.holds.send = readIn(5000)
    await run.say('run the tests')
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS * 2)
    expect([run.inserts(), run.enters(), run.played().at(-1)]).toEqual([['run the tests'], 1, 'sent'])
  })

  it('never brings the words of a refused turn into the input later', async () => {
    const run = await dictating()
    run.holds.deliver = readIn(60000)
    await run.say('run the tests')
    await vi.advanceTimersByTimeAsync(SEND_WAIT_MS)
    expect([run.played().at(-1), run.dictation.keptFor('tab-1')]).toEqual(['unsent', 'unread'])
    run.holds.deliver = async () => ''
    run.listing.value = { state: 'ok' }
    await flush()
    expect([run.inserts(), draftOf(ID)]).toEqual([[], 'run the tests'])
    await run.hear()
    expect(run.spoken).toHaveLength(2)
  })
})

describe('words that cannot be pasted', () => {
  it.each([
    ['the prompt has left the screen', (pane) => (pane.typedAlready = 'hidden')],
    ['the pane does not take them', (pane) => (pane.insert = () => false)]
  ])('end the turn at once with a notice when %s', async (_, hide) => {
    const run = await dictating()
    const pane = run.panes.value['tab-1']
    const insert = pane.insert
    hide(pane)
    await run.say('run the tests')
    expect([run.played().at(-1), run.dictation.keptFor('tab-1'), run.reports.at(-1)]).toEqual(['unsent', 'prompt', 'handsFree.unsentKept'])
    pane.typedAlready = ''
    pane.insert = insert
    pane.pasteBlocked = 'prompt'
    await flush()
    pane.pasteBlocked = ''
    await flush()
    expect(run.inserts()).toEqual([])
  })

  it.each([
    ['a shell command', '! rm the build folder'],
    ['a command of the agent', '/clear'],
    ['a command hidden behind invisible characters', '\u200b\u2066/clear']
  ])('include those that would start %s', async (_, words) => {
    const run = await dictating()
    await run.say(words)
    expect([run.inserts(), run.enters(), run.played().at(-1), run.dictation.keptFor('tab-1')]).toEqual([[], 0, 'unsent', 'unsent'])
  })

  it('are dropped when the mode is turned off as the recording ends', async () => {
    const run = await dictating()
    run.dictation.stop()
    run.handsFree.end()
    await run.say('run the tests')
    expect([run.inserts(), draftOf(ID)]).toEqual([[], ''])
  })
})
