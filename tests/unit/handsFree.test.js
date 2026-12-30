import { effectScope, reactive, ref } from 'vue'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { draftId, draftOf, keepDraft } from '../../src/shared/prompt'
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

function setup() {
  const events = []
  const page = fakePage()
  vi.stubGlobal('document', page)
  const onScreen = ref(ID)
  const listing = ref({ state: 'ok' })
  const session = reactive({ name: 'api', tabs: [{ tmuxName: 'tab-1', kind: 'claude', state: null }, { tmuxName: 'tab-2', kind: 'claude', state: null }] })
  const panes = ref({ 'tab-1': fakePane(events), 'tab-2': fakePane(events) })
  const watchers = []
  const spoken = []
  const reports = []
  const tabNamed = (name) => session.tabs.find((tab) => tab.tmuxName === name)
  const readHold = async (name) => (tabNamed(name)?.state?.name === 'waiting' ? 'waiting' : '')
  const report = (key) => reports.push(key)

  function make() {
    const scope = effectScope()
    scopes.push(scope)
    return scope.run(() => {
      const dictation = useDictation({
        dictate: (live) => {
          live.recording()
          return new Promise((resolve) => spoken.push(resolve))
        },
        halt: async () => {},
        drop: async () => spoken.at(-1)(null),
        shown: () => onScreen.value,
        readHold,
        reports: () => false,
        panes: () => panes.value,
        scope: () => session.name,
        tabs: () => session.tabs,
        idOf: (name) => draftId('m1', name),
        status: () => listing.value,
        report
      })
      const { submit } = useSend({ readHold, reports: () => false, panes: () => panes.value, shown: () => (dictation.listening.value ? '' : onScreen.value), report })
      const handsFree = useHandsFree({
        watchKeyword: (keyword, { ready }) => {
          const watcher = { keyword }
          watchers.push(watcher)
          ready()
          return new Promise((resolve, reject) => Object.assign(watcher, { resolve, reject }))
        },
        stopKeyword: async (forget) => {
          events.push(['stop', forget])
          watchers.at(-1)?.resolve(false)
        },
        keyword: () => 'ok majordome',
        play: async (name) => events.push(['play', name]),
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
  return { events, page, onScreen, listing, session, panes, watchers, spoken, reports, handsFree, dictation, make, hear, say, played, enters }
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

  it('does not press Enter for an older text before the new one is pasted', async () => {
    const run = setup()
    const pane = run.panes.value['tab-1']
    pane.sendable = true
    const insert = pane.insert
    pane.insert = () => false
    run.handsFree.start('tab-1')
    await flush()
    await run.hear()
    await run.say('and the lint')
    expect(run.enters()).toBe(0)
    pane.insert = insert
    pane.pasteBlocked = 'later'
    await flush()
    pane.pasteBlocked = ''
    await flush()
    expect(run.events.filter(([name]) => name === 'insert' || name === 'enter')).toEqual([['insert', 'and the lint'], ['enter']])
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
