import { createSSRApp, effectScope, nextTick, reactive, ref } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createMockBackend } from '../../src/backend/mock'
import { paneCovered, useCover } from '../../src/shared/overlays'
import { draftId, draftOf, keepDraft } from '../../src/shared/prompt'
import ControlBar from '../../src/components/ControlBar.vue'
import { i18n } from '../../src/i18n'
import { CLOSED_AT_ONCE_MS, useDictation } from '../../src/shared/useDictation'

const ID = draftId('m1', 'tab-1')
const SPOKEN = 'run the tests again, then show me the diff'
const scopes = []

function fakePage() {
  const page = { body: {}, activeElement: null }
  const element = (name) => ({ name, focus: () => (page.activeElement = element(name)), blur: () => (page.activeElement = page.body) })
  page.activeElement = element('terminal')
  return page
}

async function settle() {
  for (let turn = 0; turn < 5; turn += 1) {
    await new Promise((resolve) => setTimeout(resolve, 0))
    await nextTick()
  }
}

function setup({ query = '?dictate=sheet', hushes = true, readHold, reports: hasReported, dictate, now, batch } = {}) {
  const listing = ref({ state: 'ok' })
  const page = fakePage()
  vi.stubGlobal('document', page)
  const backend = createMockBackend(query)
  const inserted = []
  const pane = reactive({
    attached: true,
    hush: () => hushes && page.activeElement.blur?.(),
    insert: (text) => {
      inserted.push(text)
      return true
    }
  })
  const session = reactive({ name: 'api', tabs: [{ tmuxName: 'tab-1', state: null }] })
  const reports = []
  const panes = ref({ 'tab-1': pane })
  const onScreen = ref(ID)
  const scope = effectScope()
  scopes.push(scope)
  const dictation = scope.run(() =>
    useDictation({
      dictate: dictate || ((events) => backend.dictate('en', events)),
      halt: () => backend.dictationStop(),
      drop: () => backend.dictationCancel(),
      shown: () => (paneCovered.value ? '' : onScreen.value),
      now,
      batch,
      readHold: readHold || (async () => (session.tabs[0]?.state?.name === 'waiting' ? 'waiting' : '')),
      reports: hasReported || ((name) => Boolean(session.tabs.find((tab) => tab.tmuxName === name)?.state)),
      panes: () => panes.value,
      scope: () => session.name,
      tabs: () => session.tabs,
      idOf: (name) => draftId('m1', name),
      status: () => listing.value,
      report: (key) => reports.push(key)
    })
  )
  return { page, backend, pane, session, listing, inserted, reports, dictation, panes, scope, onScreen }
}

afterEach(() => {
  scopes.splice(0).forEach((scope) => scope.stop())
  vi.unstubAllGlobals()
  keepDraft(ID, '')
})

describe('a dictation from the mic on the prompt', () => {
  it('sends the user to the settings of the phone when the server route is refused the microphone', async () => {
    const { reports, dictation } = setup({ query: '?dictate=denied', batch: () => true })
    await dictation.listen('tab-1')
    expect(reports.at(-1)).toBe('errors.microphone_denied')
  })

  it('comes back to the tab it left, with no field focused', async () => {
    const { page, inserted, dictation } = setup()
    await dictation.listen('tab-1')
    await settle()
    expect(inserted).toEqual([SPOKEN])
    expect(page.activeElement).toBe(page.body)
    expect(draftOf(ID)).toBe('')
  })

  it('would get the focus back from the speech sheet if the terminal kept it', async () => {
    const { page, dictation } = setup({ hushes: false })
    await dictation.listen('tab-1')
    expect(page.activeElement.name).toBe('terminal')
  })

  it('is kept while the terminal is not attached, then inserted', async () => {
    const { pane, inserted, dictation } = setup()
    pane.attached = false
    await dictation.listen('tab-1')
    await settle()
    expect(inserted).toEqual([])
    expect(draftOf(ID)).toBe(SPOKEN)
    pane.attached = true
    await settle()
    expect(inserted).toEqual([SPOKEN])
    expect(draftOf(ID)).toBe('')
  })

  it('is kept while the tab waits for an answer, then inserted', async () => {
    const { session, inserted, dictation } = setup()
    session.tabs[0].state = { name: 'waiting' }
    await dictation.listen('tab-1')
    await settle()
    expect(inserted).toEqual([])
    session.tabs[0].state = { name: 'working' }
    await settle()
    expect(inserted).toEqual([SPOKEN])
  })

  function answering(harness) {
    const { pane, session } = harness
    session.tabs[0].state = { name: 'waiting' }
    pane.answerRow = true
    pane.holdsAnswerRow = () => pane.answerRow
    return harness
  }

  it('goes once into the free-text answer of a question, though the tab waits', async () => {
    const { session, inserted, dictation } = answering(setup())
    await dictation.listen('tab-1')
    await settle()
    expect([inserted, draftOf(ID)]).toEqual([[SPOKEN], ''])
    session.tabs[0].state = { name: 'working' }
    await settle()
    expect(inserted).toEqual([SPOKEN])
  })

  it('is kept when the answer row is left while the states are read, then inserted once it is back', async () => {
    let answer = null
    const { pane, inserted, dictation } = answering(setup({ readHold: () => new Promise((resolve) => (answer = resolve)) }))
    await dictation.listen('tab-1')
    await settle()
    pane.holdsAnswerRow = () => false
    pane.answerRow = false
    answer('waiting')
    await settle()
    expect([inserted, draftOf(ID), dictation.keptFor('tab-1')]).toEqual([[], SPOKEN, 'waiting'])
    pane.holdsAnswerRow = () => true
    pane.answerRow = true
    await settle()
    answer('waiting')
    await settle()
    expect([inserted, draftOf(ID)]).toEqual([[SPOKEN], ''])
  })

  it('is read again from the screen just before the paste', async () => {
    let harness = null
    harness = answering(
      setup({
        readHold: async () => {
          harness.pane.holdsAnswerRow = () => false
          return 'waiting'
        }
      })
    )
    const { inserted, dictation } = harness
    await dictation.listen('tab-1')
    await settle()
    expect([inserted, draftOf(ID)]).toEqual([[], SPOKEN])
  })

  it('is not given a text that was dictated for the prompt', async () => {
    const { pane, session, inserted, dictation } = setup()
    pane.attached = false
    await dictation.listen('tab-1')
    await settle()
    answering({ pane, session })
    pane.attached = true
    await settle()
    expect([inserted, draftOf(ID), dictation.keptFor('tab-1')]).toEqual([[], SPOKEN, 'waiting'])
    pane.answerRow = false
    session.tabs[0].state = { name: 'working' }
    await settle()
    expect(inserted).toEqual([SPOKEN])
  })

  it('tells the screen which paste is meant for it', async () => {
    const asked = []
    const { pane, dictation } = setup()
    const insert = pane.insert
    pane.insert = (text, how) => {
      asked.push(how)
      return insert(text)
    }
    await dictation.listen('tab-1')
    await settle()
    answering({ pane, session: { tabs: [{}] } })
    await dictation.listen('tab-1')
    await settle()
    expect(asked).toEqual([{ answer: false }, { answer: true }])
  })

  it('does not take along a text already kept for the prompt', async () => {
    const { pane, session, inserted, dictation } = setup()
    session.tabs[0].kind = 'claude'
    dictation.accept('tab-1', 'heard freely', { kind: 'claude', turn: true, park: 'unsent' })
    await settle()
    answering({ pane, session })
    await dictation.listen('tab-1')
    await settle()
    expect([inserted, dictation.keptFor('tab-1')]).toEqual([[], 'waiting'])
  })

  it('never takes a sentence of free listening while the tab waits', async () => {
    const { session, inserted, dictation } = answering(setup())
    session.tabs[0].kind = 'claude'
    dictation.accept('tab-1', SPOKEN, { kind: 'claude', turn: true })
    await settle()
    expect([inserted, draftOf(ID), dictation.keptFor('tab-1')]).toEqual([[], SPOKEN, 'waiting'])
  })

  it('shows what is being dictated on that row, but not what free listening hears', () => {
    const { pane, dictation } = answering(setup())
    const shown = []
    pane.preview = (text) => shown.push(text)
    dictation.hear('tab-1', 'heard freely')
    dictation.hear('tab-1', 'asked for', true)
    pane.answerRow = false
    dictation.hear('tab-1', 'asked for', true)
    expect(shown).toEqual(['', 'asked for', ''])
  })

  function offScreen(pane, inserted) {
    const screen = { block: 'prompt', released: 0 }
    pane.insert = (text) => {
      if (screen.block) {
        pane.pasteBlocked = screen.block
        return false
      }
      inserted.push(text)
      return true
    }
    pane.releasePaste = () => {
      screen.released += 1
      pane.pasteBlocked = ''
    }
    screen.back = () => {
      screen.block = ''
      pane.pasteBlocked = ''
    }
    return screen
  }

  it('is kept while the prompt of the agent is not on screen, then inserted once', async () => {
    const { pane, inserted, dictation } = setup()
    const screen = offScreen(pane, inserted)
    await dictation.listen('tab-1')
    await settle()
    expect(inserted).toEqual([])
    expect(draftOf(ID)).toBe(SPOKEN)
    expect(dictation.keptFor('tab-1')).toBe('prompt')
    screen.back()
    await settle()
    expect(inserted).toEqual([SPOKEN])
    expect(draftOf(ID)).toBe('')
    expect(dictation.keptFor('tab-1')).toBe('')
  })

  it('is dropped by its notice, and never comes back', async () => {
    const { pane, inserted, dictation } = setup()
    const screen = offScreen(pane, inserted)
    await dictation.listen('tab-1')
    await settle()
    dictation.discard('tab-1')
    expect([draftOf(ID), dictation.keptFor('tab-1'), screen.released]).toEqual(['', '', 1])
    screen.back()
    await settle()
    expect(inserted).toEqual([])
  })

  it('says why it waits', async () => {
    const { pane, session, listing, dictation } = setup()
    pane.attached = false
    await dictation.listen('tab-1')
    await settle()
    expect(dictation.keptFor('tab-1')).toBe('terminal')
    pane.attached = true
    pane.pasteBlocked = 'screen'
    expect(dictation.keptFor('tab-1')).toBe('screen')
    session.tabs[0].state = { name: 'waiting' }
    expect(dictation.keptFor('tab-1')).toBe('waiting')
    session.tabs[0].state = { name: 'working' }
    listing.value = { state: 'error' }
    pane.pasteBlocked = ''
    expect(dictation.keptFor('tab-1')).toBe('unread')
  })

  it('never goes to anything but the agent it was dictated for', async () => {
    const { pane, session, inserted, dictation } = setup()
    session.tabs[0].kind = 'claude'
    const screen = offScreen(pane, inserted)
    await dictation.listen('tab-1')
    await settle()
    for (const kind of ['bash', 'opencode', 'codex']) {
      session.tabs[0].kind = kind
      screen.back()
      await settle()
      expect([inserted, dictation.keptFor('tab-1')]).toEqual([[], 'agent'])
    }
    session.tabs[0].kind = 'claude'
    await settle()
    expect(inserted).toEqual([SPOKEN])
  })

  it('gives way to the words dictated for what the tab runs now', async () => {
    const { pane, session, inserted, dictation } = setup()
    session.tabs[0].kind = 'claude'
    const screen = offScreen(pane, inserted)
    await dictation.listen('tab-1')
    await settle()
    session.tabs[0].kind = 'bash'
    screen.back()
    await dictation.listen('tab-1')
    await settle()
    expect([inserted, draftOf(ID)]).toEqual([[SPOKEN], ''])
  })

  it('does not go to the shell when the agent leaves while the states are read', async () => {
    let answer = null
    const { session, inserted, dictation } = setup({ readHold: () => new Promise((resolve) => (answer = resolve)) })
    session.tabs[0].kind = 'claude'
    await dictation.listen('tab-1')
    await settle()
    session.tabs[0].kind = 'bash'
    answer('')
    await settle()
    expect([inserted, draftOf(ID)]).toEqual([[], SPOKEN])
  })

  it('stays bound to its agent in a screen that is built again', async () => {
    const first = setup()
    first.session.tabs[0].kind = 'claude'
    first.pane.attached = false
    await first.dictation.listen('tab-1')
    await settle()
    first.scope.stop()
    const second = setup()
    second.session.tabs[0].kind = 'bash'
    await settle()
    expect([second.inserted, second.dictation.keptFor('tab-1')]).toEqual([[], 'agent'])
  })

  it('is on its way from the square to the terminal while the states are read', async () => {
    let answer = null
    const { dictation } = setup({ readHold: () => new Promise((resolve) => (answer = resolve)) })
    await dictation.listen('tab-1')
    await settle()
    expect(dictation.delivers('tab-1')).toBe(true)
    answer('')
    await settle()
    expect(dictation.delivers('tab-1')).toBe(false)
  })

  it('is held when the states read just before say the tab waits', async () => {
    let session = null
    const harness = setup({
      readHold: async () => {
        session.tabs[0].state = { name: 'waiting' }
        return 'waiting'
      }
    })
    session = harness.session
    await harness.dictation.listen('tab-1')
    await settle()
    expect(harness.inserted).toEqual([])
    expect(draftOf(ID)).toBe(SPOKEN)
  })

  it('is inserted without the states when they cannot be read', async () => {
    const { inserted, dictation } = setup({ readHold: async () => 'unread' })
    await dictation.listen('tab-1')
    await settle()
    expect(inserted).toEqual([SPOKEN])
  })

  it('is kept for a tab that has reported a state when the states cannot be read, then inserted', async () => {
    const answers = ['unread', '']
    const { session, listing, inserted, dictation } = setup({ readHold: async () => answers.shift() })
    session.tabs[0].state = { name: 'working' }
    await dictation.listen('tab-1')
    await settle()
    expect(inserted).toEqual([])
    expect(draftOf(ID)).toBe(SPOKEN)
    expect(dictation.keptFor('tab-1')).not.toBe('')
    listing.value = { state: 'ok' }
    await settle()
    expect(inserted).toEqual([SPOKEN])
    expect(dictation.keptFor('tab-1')).toBe('')
  })

  it('waits without asking while the listing of such a tab fails', async () => {
    const readHold = vi.fn(async () => '')
    const { session, listing, inserted, dictation } = setup({ readHold })
    session.tabs[0].state = { name: 'working' }
    listing.value = { state: 'error' }
    await dictation.listen('tab-1')
    await settle()
    expect(readHold).not.toHaveBeenCalled()
    expect(dictation.keptFor('tab-1')).not.toBe('')
    listing.value = { state: 'ok' }
    await settle()
    expect(inserted).toEqual([SPOKEN])
  })

  it('is kept for a tab that has reported a state before and shows none now', async () => {
    const { inserted, dictation } = setup({ readHold: async () => 'unread', reports: () => true })
    await dictation.listen('tab-1')
    await settle()
    expect(inserted).toEqual([])
    expect(draftOf(ID)).toBe(SPOKEN)
  })

  it('stays said kept, and not on its way, while a later listing is read for it', async () => {
    const reads = []
    const { listing, dictation } = setup({ readHold: () => new Promise((resolve) => reads.push(resolve)), reports: () => true })
    await dictation.listen('tab-1')
    await settle()
    expect(dictation.delivers('tab-1')).toBe(true)
    reads[0]('unread')
    await settle()
    listing.value = { state: 'ok' }
    await settle()
    expect(reads).toHaveLength(2)
    expect(dictation.delivers('tab-1')).toBe(false)
    expect(dictation.keptFor('tab-1')).not.toBe('')
  })

  it('asks again only when a new listing comes', async () => {
    const readHold = vi.fn(async () => 'unread')
    const { session, listing, inserted, dictation } = setup({ readHold })
    session.tabs[0].state = { name: 'done' }
    await dictation.listen('tab-1')
    await settle()
    await settle()
    expect(readHold).toHaveBeenCalledTimes(1)
    listing.value = { state: 'ok' }
    await settle()
    expect(readHold).toHaveBeenCalledTimes(2)
    expect(inserted).toEqual([])
  })

  it('is forgotten with its tab', async () => {
    const { pane, session, inserted, dictation } = setup()
    pane.attached = false
    await dictation.listen('tab-1')
    session.tabs = []
    await settle()
    expect(draftOf(ID)).toBe('')
    expect(inserted).toEqual([])
  })

  it('reports a failure of the service', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const { inserted, reports, dictation } = setup({ query: '?dictate=fail' })
    await dictation.listen('tab-1')
    expect(reports.at(-1)).toBe('errors.dictation_failed')
    expect(inserted).toEqual([])
    vi.restoreAllMocks()
  })

  it('says that nothing was heard', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const { inserted, reports, dictation } = setup({ query: '?dictate=nothing' })
    await dictation.listen('tab-1')
    expect(reports.at(-1)).toBe('errors.dictation_nothing')
    expect(inserted).toEqual([])
    vi.restoreAllMocks()
  })

  function closedAfter(duration) {
    let time = 0
    return setup({
      now: () => time,
      dictate: async () => {
        time += duration
        return null
      }
    })
  }

  it('inserts nothing and says so when the reply is empty', async () => {
    const { reports, inserted, dictation } = setup({ dictate: async () => '' })
    await dictation.listen('tab-1')
    await settle()
    expect(reports.at(-1)).toBe('errors.dictation_nothing')
    expect([inserted, draftOf(ID)]).toEqual([[], ''])
  })

  it('says nothing when the speech sheet is closed by hand', async () => {
    const { inserted, reports, dictation } = closedAfter(CLOSED_AT_ONCE_MS)
    await dictation.listen('tab-1')
    await settle()
    expect(reports).toEqual([''])
    expect(inserted).toEqual([])
    expect(dictation.listening.value).toBe(false)
  })

  it('says the service did not answer when it closes at once', async () => {
    const { reports, dictation } = closedAfter(CLOSED_AT_ONCE_MS - 1)
    await dictation.listen('tab-1')
    expect(reports.at(-1)).toBe('errors.dictation_failed')
  })
})

const OTHER = draftId('m1', 'tab-2')

function withSecondTab(harness) {
  const inserted = []
  harness.session.tabs.push({ tmuxName: 'tab-2', state: null })
  harness.panes.value['tab-2'] = reactive({ attached: true, insert: (text) => Boolean(inserted.push(text)) })
  return inserted
}

async function speaking() {
  const harness = setup({ query: '' })
  const ended = vi.spyOn(harness.backend, 'dictationStop')
  const dropped = vi.spyOn(harness.backend, 'dictationCancel')
  const done = harness.dictation.listen('tab-1')
  await settle()
  return { ...harness, ended, dropped, done }
}

describe('a dictation recorded inside Drover', () => {
  afterEach(() => keepDraft(OTHER, ''))

  it('gives the terminal nothing before it is stopped, and the text once after', async () => {
    const { dictation, inserted, done } = await speaking()
    expect(dictation.recording.value).toBe(true)
    expect([inserted, draftOf(ID)]).toEqual([[], ''])
    dictation.stop()
    dictation.stop()
    expect(dictation.recording.value).toBe(false)
    await done
    await settle()
    expect(inserted).toEqual([SPOKEN])
    expect(dictation.listening.value).toBe(false)
  })

  it('inserts and reports nothing when it is cancelled', async () => {
    const { dictation, inserted, reports, done, dropped } = await speaking()
    dictation.cancel()
    await done
    await settle()
    expect(dropped).toHaveBeenCalledTimes(1)
    expect([inserted, reports, draftOf(ID)]).toEqual([[], [''], ''])
    expect(dictation.listening.value).toBe(false)
  })

  it('stops on a change of tab, and the text goes to the tab where it started', async () => {
    const harness = await speaking()
    const elsewhere = withSecondTab(harness)
    harness.onScreen.value = OTHER
    await harness.done
    await settle()
    expect(harness.ended).toHaveBeenCalledTimes(1)
    expect([harness.inserted, elsewhere]).toEqual([[SPOKEN], []])
  })

  it('stops as soon as it records when the tab was left while it started', async () => {
    const harness = setup({ query: '' })
    const elsewhere = withSecondTab(harness)
    const done = harness.dictation.listen('tab-1')
    harness.onScreen.value = OTHER
    await done
    await settle()
    expect([harness.inserted, elsewhere]).toEqual([[SPOKEN], []])
  })

  it('is cancelled when its tab is closed, even as another one takes the screen', async () => {
    const harness = await speaking()
    const elsewhere = withSecondTab(harness)
    harness.session.tabs.shift()
    harness.onScreen.value = OTHER
    await harness.done
    await settle()
    expect(harness.dropped).toHaveBeenCalledTimes(1)
    expect(harness.ended).not.toHaveBeenCalled()
    expect([harness.inserted, elsewhere, draftOf(ID)]).toEqual([[], [], ''])
  })

  it('keeps the text as a draft when its screen goes away', async () => {
    const { scope, inserted, done } = await speaking()
    scope.stop()
    await done
    expect([inserted, draftOf(ID)]).toEqual([[], SPOKEN])
  })

  it('stops when the list of sessions or a dialog covers the pane, and keeps the text', async () => {
    const harness = await speaking()
    const covered = ref(false)
    const cover = effectScope()
    cover.run(() => useCover(() => covered.value))
    covered.value = true
    await harness.done
    await settle()
    expect(harness.ended).toHaveBeenCalledTimes(1)
    expect(harness.dropped).not.toHaveBeenCalled()
    expect(harness.inserted).toEqual([SPOKEN])
    cover.stop()
  })

  it('has a stop control for as long as it records, whatever the agent asks meanwhile', async () => {
    const harness = setup({ query: '' })
    const drawn = () =>
      renderToString(
        createSSRApp(ControlBar, {
          dictates: true,
          listening: harness.dictation.listening.value,
          recording: harness.dictation.recording.value,
          frozen: true
        }).use(i18n)
      )
    const done = harness.dictation.listen('tab-1')
    await settle()
    const bar = await drawn()
    expect(bar).toContain('control-bar__mic--recording')
    expect(bar).not.toContain('disabled')
    harness.dictation.stop()
    await done
    expect(await drawn()).not.toContain('control-bar__mic--recording')
  })

  it('says nothing when Drover is left before it records', async () => {
    const { reports, inserted, dictation } = setup({ query: '?dictate=left', now: () => 0 })
    await dictation.listen('tab-1')
    await settle()
    expect(reports).toEqual([''])
    expect(inserted).toEqual([])
    expect(dictation.listening.value).toBe(false)
  })

  it('keeps the words of a recording that another one follows', async () => {
    const backend = createMockBackend('')
    let began = 0
    const recording = () => (began += 1)
    const first = backend.dictate('en', { recording })
    await settle()
    const second = backend.dictate('en', { recording })
    await expect(first).resolves.toBe(SPOKEN)
    await settle()
    await backend.dictationCancel()
    await expect(second).resolves.toBeNull()
    expect(began).toBe(2)
  })

  it('records once at a time', async () => {
    const { backend, dictation, done } = await speaking()
    const asked = vi.spyOn(backend, 'dictate')
    await dictation.listen('tab-1')
    expect(asked).not.toHaveBeenCalled()
    dictation.cancel()
    await done
  })

  it('says that the microphone was refused', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const { inserted, reports, dictation } = setup({ query: '?dictate=denied' })
    await dictation.listen('tab-1')
    expect(reports.at(-1)).toBe('errors.dictation_denied')
    expect(inserted).toEqual([])
    vi.restoreAllMocks()
  })
})

function talking({ query = '', readHold } = {}) {
  const heard = {}
  const dictate = (events) =>
    new Promise((resolve, reject) => {
      Object.assign(heard, { say: events.partial, end: resolve, fail: reject })
      events.recording()
    })
  const harness = setup({ query, dictate, readHold })
  const shown = []
  harness.pane.preview = (text) => shown.push(text)
  const done = harness.dictation.listen('tab-1')
  return { ...harness, heard, shown, done }
}

describe('the words shown while they are spoken', () => {
  it('are replaced by their corrections, then pasted once', async () => {
    const { dictation, heard, shown, inserted, done } = talking()
    heard.say('run the text')
    heard.say('run the tests again')
    expect(shown).toEqual(['run the text', 'run the tests again'])
    expect([inserted, draftOf(ID)]).toEqual([[], ''])
    dictation.stop()
    heard.say(SPOKEN)
    heard.end(SPOKEN)
    await done
    await settle()
    expect(inserted).toEqual([SPOKEN])
    expect(shown.at(-1)).toBe('')
  })

  it('hold no control character', async () => {
    const { heard, shown, done } = talking()
    heard.say('run\nthe tests\x1b')
    expect(shown).toEqual(['run the tests'])
    heard.end(null)
    await done
  })

  it('leave nothing after the back button, even when more arrive', async () => {
    const { dictation, heard, shown, inserted, done } = talking()
    heard.say('run the')
    dictation.cancel()
    expect(shown).toEqual(['run the', ''])
    heard.say('run the tests')
    heard.end(null)
    await done
    await settle()
    expect(shown.slice(2).filter(Boolean)).toEqual([])
    expect([inserted, draftOf(ID)]).toEqual([[], ''])
  })

  it('are cleared by a change of tab, and never shown in the other one', async () => {
    const harness = talking()
    const elsewhere = withSecondTab(harness)
    harness.heard.say('run the')
    harness.onScreen.value = OTHER
    await nextTick()
    harness.heard.say('run the tests')
    expect(harness.shown.at(-1)).toBe('')
    harness.heard.end(SPOKEN)
    await harness.done
    await settle()
    expect(harness.shown.slice(1).filter(Boolean)).toEqual([])
    expect([harness.inserted, elsewhere]).toEqual([[SPOKEN], []])
  })

  it('are not shown over a tab that waits for an answer', async () => {
    const { session, heard, shown, inserted, done } = talking()
    session.tabs[0].state = { name: 'waiting' }
    heard.say('yes')
    heard.end('yes')
    await done
    await settle()
    expect(shown.filter(Boolean)).toEqual([])
    expect(inserted).toEqual([])
    expect(draftOf(ID)).toBe('yes')
  })

  it('go when the tab starts waiting, even if nothing more is said', async () => {
    const { session, heard, shown, done } = talking()
    heard.say('run the')
    session.tabs[0].state = { name: 'waiting' }
    await nextTick()
    expect(shown).toEqual(['run the', ''])
    heard.end(null)
    await done
  })

  it('stay until the states are read and the text is pasted', async () => {
    let answer = null
    const { heard, shown, inserted, done } = talking({ readHold: () => new Promise((resolve) => (answer = resolve)) })
    heard.say('run the')
    heard.end(SPOKEN)
    await done
    await settle()
    expect(shown).toEqual(['run the'])
    answer('')
    await settle()
    expect(inserted).toEqual([SPOKEN])
    expect(shown).toEqual(['run the', ''])
  })

  it('are cleared when the text is kept for later', async () => {
    const { pane, heard, shown, done } = talking()
    pane.attached = false
    heard.say('run the')
    heard.end(SPOKEN)
    await done
    await settle()
    expect(shown.at(-1)).toBe('')
    expect(draftOf(ID)).toBe(SPOKEN)
  })

  it('are cleared when the service fails', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const { heard, shown, done } = talking()
    heard.say('run the')
    heard.fail(Object.assign(new Error('failed'), { code: 'dictation_failed' }))
    await done
    expect(shown.at(-1)).toBe('')
    vi.restoreAllMocks()
  })

  it('change nothing with a service that gives none', async () => {
    const { heard, shown, inserted, done } = talking()
    heard.end(SPOKEN)
    await done
    await settle()
    expect(shown.filter(Boolean)).toEqual([])
    expect(inserted).toEqual([SPOKEN])
  })

  it('grow and are corrected in the preview, and stop with the recording', async () => {
    vi.useFakeTimers()
    const backend = createMockBackend('')
    const said = []
    const done = backend.dictate('en', { partial: (text) => said.push(text) })
    await vi.advanceTimersByTimeAsync(1100)
    expect(said).toEqual(['run the text', 'run the tests again then'])
    await backend.dictationStop()
    await expect(done).resolves.toBe(SPOKEN)
    await vi.advanceTimersByTimeAsync(2000)
    expect(said).toHaveLength(2)
    vi.useRealTimers()
  })
})
