import { effectScope, nextTick, reactive, ref } from 'vue'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { createMockBackend } from '../../src/backend/mock'
import { draftId, draftOf, keepDraft } from '../../src/shared/prompt'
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

function setup({ query = '', hushes = true, readHold, dictate, now } = {}) {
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
  const scope = effectScope()
  scopes.push(scope)
  const dictation = scope.run(() =>
    useDictation({
      dictate: dictate || (() => backend.dictate('en')),
      now,
      readHold: readHold || (async () => (session.tabs[0]?.state?.name === 'waiting' ? 'waiting' : '')),
      panes: () => panes.value,
      scope: () => session.name,
      tabs: () => session.tabs,
      idOf: (name) => draftId('m1', name),
      status: () => listing.value,
      report: (key) => reports.push(key)
    })
  )
  return { page, backend, pane, session, listing, inserted, reports, dictation, panes, scope }
}

afterEach(() => {
  scopes.splice(0).forEach((scope) => scope.stop())
  vi.unstubAllGlobals()
  keepDraft(ID, '')
})

describe('a dictation from the mic on the prompt', () => {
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
    expect(dictation.keeps('tab-1')).toBe(true)
    listing.value = { state: 'ok' }
    await settle()
    expect(inserted).toEqual([SPOKEN])
    expect(dictation.keeps('tab-1')).toBe(false)
  })

  it('waits without asking while the listing of such a tab fails', async () => {
    const readHold = vi.fn(async () => '')
    const { session, listing, inserted, dictation } = setup({ readHold })
    session.tabs[0].state = { name: 'working' }
    listing.value = { state: 'error' }
    await dictation.listen('tab-1')
    await settle()
    expect(readHold).not.toHaveBeenCalled()
    expect(dictation.keeps('tab-1')).toBe(true)
    listing.value = { state: 'ok' }
    await settle()
    expect(inserted).toEqual([SPOKEN])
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
