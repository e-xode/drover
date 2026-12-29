import { describe, expect, it, vi } from 'vitest'
import { reactive } from 'vue'
import { createMockBackend } from '../../src/backend/mock'
import { readHidden } from '../../src/shared/hidden'
import { DEFAULT_NOTICES } from '../../src/shared/notices'
import { readSeen, seenKey } from '../../src/shared/seen'
import { arrivesDone, asideMark, machineFinished, machineState, mostUrgent, movingStates, sessionFinished, sessionState, stateLabelKey, stateShape, tabState, waitingCount } from '../../src/shared/states'
import { createFleetActions } from '../../src/stores/fleet'

function memory() {
  const values = new Map()
  return { getItem: (key) => values.get(key) ?? null, setItem: (key, value) => values.set(key, value), removeItem: (key) => values.delete(key) }
}

function blank(storage) {
  return reactive({ ready: false, startupError: null, key: { state: 'missing' }, machines: [], sessions: {}, status: {}, engine: {}, windows: {}, selection: null, activeTab: {}, seen: readSeen(storage), collapsed: [], hidden: readHidden(storage), peeked: [], quiet: [], noticeSettings: DEFAULT_NOTICES, notices: [] })
}

async function setup(search = 'states', storage = memory(), api = createMockBackend(search)) {
  const state = blank(storage)
  const actions = createFleetActions(api, state, storage)
  actions.start()
  await new Promise((resolve) => setTimeout(resolve, 0))
  return { state, actions, storage, api }
}

function sessionOf(state, machineId, name) {
  return state.sessions[machineId].find((session) => session.name === name)
}

function tabOf(state, machineId, tmuxName) {
  return state.sessions[machineId].flatMap((session) => session.tabs).find((tab) => tab.tmuxName === tmuxName)
}

describe('session states', () => {
  it('orders states: failed, waiting, working, failed and seen, finished, finished and seen', () => {
    expect(mostUrgent(['working', 'done', null, 'failed', 'waiting'])).toBe('failed')
    expect(mostUrgent(['working', 'failedSeen', 'waiting'])).toBe('waiting')
    expect(mostUrgent(['working', 'failedSeen', 'done'])).toBe('working')
    expect(mostUrgent(['seen', 'failedSeen', 'done'])).toBe('failedSeen')
    expect(mostUrgent(['working', 'done', 'waiting', 'seen'])).toBe('waiting')
    expect(mostUrgent(['working', 'done', 'seen'])).toBe('working')
    expect(mostUrgent(['seen', 'done'])).toBe('done')
    expect(mostUrgent(['seen', null])).toBe('seen')
    expect(mostUrgent([null])).toBe(null)
  })

  it('gives each tab its own state, and a session or a machine the highest one only', async () => {
    const { state } = await setup()
    const api = sessionOf(state, 'm1', 'api')
    expect(api.tabs.map((tab) => tabState(state, 'm1', tab))).toEqual(['working', null, 'waiting', 'done'])
    expect(state.sessions.m1.map((session) => sessionState(state, 'm1', session))).toEqual(['waiting', 'waiting', 'done', 'failed', null])
    expect(['m1', 'm2', 'm3', 'm8', 'm9'].map((id) => machineState(state, id))).toEqual(['failed', 'waiting', null, 'working', null])
  })

  it('draws a seen state with the shape of its state', () => {
    expect(['working', 'waiting', 'done', 'seen', 'failed', 'failedSeen'].map(stateShape)).toEqual(['working', 'waiting', 'done', 'done', 'failed', 'failed'])
  })

  it('moves only the states that are on screen', async () => {
    const { state, actions } = await setup()
    expect(movingStates(state)).toEqual(['working', 'waiting', 'failed'])
    actions.markSeen('m1', tabOf(state, 'm1', 'drv_billing_claude_1'))
    expect(movingStates(state)).toEqual(['working', 'waiting'])
    state.status.m8 = { state: 'error', error: { code: 'unreachable' } }
    expect(movingStates(state)).toEqual(['waiting'])
    actions.select('m1', 'api')
    expect(movingStates(state)).toEqual(['working', 'waiting'])
    expect(movingStates((await setup('empty')).state)).toEqual([])
    expect(movingStates((await setup('pulse=0,0')).state)).toEqual([])
    expect(movingStates((await setup('pulse=6,0')).state)).toEqual(['working'])
    expect(movingStates((await setup('pulse=0,2')).state)).toEqual(['waiting'])
  })

  it('follows the one mark of a folded machine, and the tabs of the session on screen', async () => {
    const { state, actions } = await setup()
    actions.markSeen('m1', tabOf(state, 'm1', 'drv_billing_claude_1'))
    state.status.m2 = { state: 'error', error: { code: 'unreachable' } }
    expect(movingStates(state)).toEqual(['working', 'waiting'])
    actions.fold('m8', true)
    expect(machineState(state, 'm8')).toBe('working')
    expect(movingStates(state)).toEqual(['working', 'waiting'])
    actions.fold('m1', true)
    expect(machineState(state, 'm1')).toBe('waiting')
    actions.fold('m8', false)
    state.sessions.m8[0].tabs[0].state = { name: 'failed', kind: null, since: 9 }
    actions.fold('m8', true)
    expect(movingStates(state)).toEqual(['waiting', 'failed'])
    actions.select('m8', 'bench')
    expect(movingStates(state)).toEqual(['waiting', 'failed'])
    state.sessions.m8[1].tabs[0].state = { name: 'working', kind: null, since: 9 }
    expect(movingStates(state)).toEqual(['working', 'waiting', 'failed'])
    actions.fold('m8', false)
    actions.fold('m1', false)
    expect(state.collapsed).toEqual([])
  })

  it('names what a waiting tab waits for when the engine says it', () => {
    expect(stateLabelKey({ state: { name: 'waiting', kind: 'permission' } }, 'waiting')).toBe('states.waitingFor.permission')
    expect(stateLabelKey({ state: { name: 'waiting', kind: null } }, 'waiting')).toBe('states.waiting')
    expect(stateLabelKey({ state: { name: 'waiting', kind: 'other' } }, 'waiting')).toBe('states.waiting')
    expect(stateLabelKey({ state: { name: 'done', kind: null } }, 'done')).toBe('states.done')
  })

  it('shows no state for a machine that no longer answers', async () => {
    const { state } = await setup()
    state.status.m1 = { state: 'error', error: { code: 'unreachable' } }
    expect(machineState(state, 'm1')).toBe(null)
    expect(sessionOf(state, 'm1', 'api').tabs.map((tab) => tabState(state, 'm1', tab))).toEqual([null, null, null, null])
    expect(waitingCount(state)).toBe(1)
  })

  it('keeps the states and the waiting count of a machine that is only slow to answer', async () => {
    const { state } = await setup()
    const waiting = waitingCount(state)
    state.status.m1 = { state: 'busy', error: null }
    expect(machineState(state, 'm1')).toBe('failed')
    expect(waitingCount(state)).toBe(waiting)
  })

  it('shows a session that waits as waiting, and counts it, beside a seen failure', async () => {
    const { state } = await setup()
    const before = waitingCount(state)
    const tabs = sessionOf(state, 'm1', 'api').tabs
    const [failed, waiting] = tabs
    failed.state = { name: 'failed', kind: null, since: 7 }
    waiting.state = { name: 'waiting', kind: 'permission', since: 7 }
    state.seen[seenKey('m1', failed.tmuxName)] = 7
    expect(sessionState(state, 'm1', sessionOf(state, 'm1', 'api'))).toBe('waiting')
    expect(waitingCount(state)).toBe(before)
  })

  it('counts the sessions that wait, not their tabs', async () => {
    const { state } = await setup()
    expect(waitingCount(state)).toBe(3)
    sessionOf(state, 'm1', 'api').tabs[0].state = { name: 'waiting', kind: 'permission', since: 5 }
    expect(waitingCount(state)).toBe(3)
    expect(waitingCount((await setup('empty')).state)).toBe(0)
  })
})

describe('a hidden session', () => {
  it('is silent while it works or has finished, on its machine and for the window timer', async () => {
    const { state, actions } = await setup()
    expect(machineState(state, 'm8')).toBe('working')
    actions.hide('m8', 'nightly')
    expect(machineState(state, 'm8')).toBe('done')
    actions.hide('m8', 'bench')
    expect(machineState(state, 'm8')).toBe(null)
    expect(asideMark(state, 'm8')).toBe(null)
    expect(movingStates(state)).toEqual(['waiting', 'failed'])
    actions.fold('m8', true)
    expect(movingStates(state)).toEqual(['waiting', 'failed'])
    expect(sessionState(state, 'm8', sessionOf(state, 'm8', 'nightly'))).toBe('working')
  })

  it('marks the hidden line and its machine when it waits or failed, and stays counted', async () => {
    const { state, actions } = await setup()
    const waiting = waitingCount(state)
    actions.hide('m2', 'release')
    expect(asideMark(state, 'm2')).toBe('waiting')
    expect(machineState(state, 'm2')).toBe('waiting')
    expect(waitingCount(state)).toBe(waiting)
    actions.hide('m1', 'billing')
    actions.hide('m1', 'api')
    expect(asideMark(state, 'm1')).toBe('failed')
    expect(machineState(state, 'm1')).toBe('failed')
    actions.markSeen('m1', tabOf(state, 'm1', 'drv_billing_claude_1'))
    expect(asideMark(state, 'm1')).toBe('waiting')
    actions.unhide('m1', 'api')
    expect(asideMark(state, 'm1')).toBe(null)
    expect(machineState(state, 'm1')).toBe('waiting')
    state.status.m2 = { state: 'error', error: { code: 'unreachable' } }
    expect(asideMark(state, 'm2')).toBe(null)
  })

  it('moves its marks only while it is on screen: shown on the right, or its list unfolded', async () => {
    const { state, actions } = await setup('pulse=1,0')
    const [working] = state.sessions.m1
    expect(movingStates(state)).toEqual(['working'])
    actions.hide('m1', working.name)
    expect(movingStates(state)).toEqual([])
    actions.peek('m1', true)
    expect(movingStates(state)).toEqual(['working'])
    actions.peek('m1', false)
    expect(movingStates(state)).toEqual([])
    actions.select('m1', working.name)
    expect(movingStates(state)).toEqual(['working'])
    actions.select('m2', 'none')
    actions.peek('m1', true)
    actions.fold('m1', true)
    expect(movingStates(state)).toEqual([])
  })
})

describe('a finished tab, once seen', () => {
  it('keeps a quieter mark, and only a finished or failed tab can be seen', async () => {
    const { state, actions, storage } = await setup()
    const tests = tabOf(state, 'm1', 'drv_api_bash_4')
    actions.markSeen('m1', tests)
    actions.markSeen('m1', tabOf(state, 'm1', 'drv_api_opencode_3'))
    actions.markSeen('m1', tabOf(state, 'm1', 'drv_api_claude_1'))
    expect(tabState(state, 'm1', tests)).toBe('seen')
    expect(tabState(state, 'm1', tabOf(state, 'm1', 'drv_api_opencode_3'))).toBe('waiting')
    expect(tabState(state, 'm1', tabOf(state, 'm1', 'drv_api_claude_1'))).toBe('working')
    expect(readSeen(storage)).toEqual({ 'm1/drv_api_bash_4': 1003 })
  })

  it('covers a failed tab too: it stays red, seen, after a poll and a restart', async () => {
    const first = await setup()
    const billing = () => sessionOf(first.state, 'm1', 'billing')
    expect(sessionState(first.state, 'm1', billing())).toBe('failed')
    first.actions.markSeen('m1', tabOf(first.state, 'm1', 'drv_billing_claude_1'))
    expect(sessionState(first.state, 'm1', billing())).toBe('failedSeen')
    await first.actions.pollOnce()
    expect(sessionState(first.state, 'm1', billing())).toBe('failedSeen')
    expect(machineState(first.state, 'm1')).toBe('waiting')
    const second = await setup('states', first.storage)
    expect(sessionState(second.state, 'm1', sessionOf(second.state, 'm1', 'billing'))).toBe('failedSeen')
  })

  it('stays seen after a poll and after the application restarts', async () => {
    const first = await setup()
    first.actions.markSeen('m1', tabOf(first.state, 'm1', 'drv_docs_claude_1'))
    await first.actions.pollOnce()
    expect(sessionState(first.state, 'm1', sessionOf(first.state, 'm1', 'docs'))).toBe('seen')
    const second = await setup('states', first.storage)
    expect(sessionState(second.state, 'm1', sessionOf(second.state, 'm1', 'docs'))).toBe('seen')
    expect(sessionState(second.state, 'm8', sessionOf(second.state, 'm8', 'bench'))).toBe('done')
  })

  it('stays seen when its session is renamed', async () => {
    const { state, actions, storage } = await setup()
    actions.markSeen('m1', tabOf(state, 'm1', 'drv_docs_claude_1'))
    await actions.renameSession('m1', 'docs', 'manual')
    expect(readSeen(storage)).toEqual({ 'm1/drv_manual_claude_1': 1004 })
    expect(sessionState(state, 'm1', sessionOf(state, 'm1', 'manual'))).toBe('seen')
  })

  it('is marked again when the tab finishes another time', async () => {
    const { state, actions, storage, api } = await setup()
    const listing = api.sessionsList
    let since = 1004
    let name = 'done'
    api.sessionsList = async (machineId) => {
      const listed = await listing(machineId)
      listed.sessions.flatMap((session) => session.tabs).filter((tab) => tab.tmuxName === 'drv_docs_claude_1').forEach((tab) => (tab.state = { name, kind: null, since }))
      return listed
    }
    actions.markSeen('m1', tabOf(state, 'm1', 'drv_docs_claude_1'))
    name = 'working'
    since = 2000
    await actions.pollOnce()
    expect(sessionState(state, 'm1', sessionOf(state, 'm1', 'docs'))).toBe('working')
    expect(readSeen(storage)).toEqual({})
    name = 'done'
    since = 2001
    await actions.pollOnce()
    expect(sessionState(state, 'm1', sessionOf(state, 'm1', 'docs'))).toBe('done')
    actions.markSeen('m1', tabOf(state, 'm1', 'drv_docs_claude_1'))
    since = 2002
    await actions.pollOnce()
    expect(sessionState(state, 'm1', sessionOf(state, 'm1', 'docs'))).toBe('done')
  })

  it('forgets a closed tab and a removed machine, and nothing while the engine is in error', async () => {
    const { state, actions, storage, api } = await setup()
    actions.markSeen('m1', tabOf(state, 'm1', 'drv_docs_claude_1'))
    actions.markSeen('m8', tabOf(state, 'm8', 'drv_bench_opencode_1'))
    const listing = api.sessionsList
    let refusal = true
    api.sessionsList = async (machineId) => (refusal && machineId === 'm1' ? { sessions: [], engine: { code: 'engine_unreachable' } } : listing(machineId))
    await actions.pollOnce()
    expect(Object.keys(readSeen(storage))).toEqual(['m1/drv_docs_claude_1', 'm8/drv_bench_opencode_1'])
    refusal = false
    await actions.killTab('m1', 'drv_docs_claude_1')
    expect(Object.keys(readSeen(storage))).toEqual(['m8/drv_bench_opencode_1'])
    await actions.removeMachine('m8')
    expect(readSeen(storage)).toEqual({})
  })

  it('reports the outdated engine of a listing', async () => {
    const { state, actions } = await setup()
    expect(state.status.m2).toMatchObject({ outdated: true })
    expect(state.status.m1.outdated).toBe(false)
    await actions.installEngine('m2')
    expect(state.status.m2.outdated).toBe(false)
  })

  it('keeps the error of a failed update on screen across polls, until an update works', async () => {
    const { state, actions, api } = await setup()
    const install = api.engineInstall
    api.engineInstall = () => Promise.reject({ code: 'engine_install_failed' })
    vi.spyOn(console, 'error').mockImplementation(() => {})
    await actions.installEngine('m2')
    await actions.pollOnce()
    vi.restoreAllMocks()
    expect(state.engine.m2).toMatchObject({ installing: false, error: { code: 'engine_install_failed' } })
    expect(state.status.m2.outdated).toBe(true)
    api.engineInstall = install
    await actions.installEngine('m2')
    expect(state.engine.m2).toBeUndefined()
    expect(state.status.m2.outdated).toBe(false)
  })

  it('adds this computer with a name only, lists it, renames and removes it', async () => {
    const { state, actions } = await setup('')
    expect(await actions.localAvailable()).toBe(true)
    const added = await actions.addLocalMachine('This computer')
    expect(added).toMatchObject({ local: true, host: '', user: '', hostKey: '' })
    expect(state.status[added.id]).toMatchObject({ state: 'ok', needs: null })
    expect(await actions.localAvailable()).toBe(false)
    await actions.addSession(added.id)
    expect(state.selection.machineId).toBe(added.id)
    await actions.renameMachine(added.id, 'Desk')
    expect(state.machines.find((machine) => machine.id === added.id)).toMatchObject({ label: 'Desk', local: true })
    await actions.removeMachine(added.id)
    expect(state.machines).toHaveLength(3)
    expect(await actions.localAvailable()).toBe(true)
  })

  it('offers this computer only where the application says it can, and asks for its engine when it lacks it', async () => {
    expect(await (await setup('local=off')).actions.localAvailable()).toBe(false)
    const { state, actions, api } = await setup('local=engine')
    api.localAvailable = () => Promise.reject({ code: 'unknown' })
    vi.spyOn(console, 'error').mockImplementation(() => {})
    expect(await actions.localAvailable()).toBe(false)
    vi.restoreAllMocks()
    const added = await actions.addLocalMachine('This computer')
    expect(state.status[added.id].needs).toMatchObject({ code: 'engine_required' })
    await actions.installEngine(added.id)
    expect(state.status[added.id].needs).toBeFalsy()
  })

  it('tells an engine of this computer that is too old from one that is missing', async () => {
    const { state, actions } = await setup('local=outdated')
    const added = await actions.addLocalMachine('This computer')
    expect(state.status[added.id]).toMatchObject({ needs: { code: 'engine_required' }, outdated: true })
    await actions.installEngine(added.id)
    expect(state.status[added.id]).toMatchObject({ needs: null, outdated: false })
  })
})

describe('the language of the interface', () => {
  it('is kept by the backend and applies at once', async () => {
    const { state, actions, api } = await setup('lang=fr')
    expect(state.settings.language).toBe('fr')
    await actions.setLanguage('auto')
    expect(state.settings.language).toBe('auto')
    expect((await api.settingsGet()).language).toBe('auto')
    expect(state.settings.terminal.fontSize).toBe(13)
  })

  it('refuses a language Drover does not have, and keeps the one in use', async () => {
    const { state, actions } = await setup('lang=fr')
    await expect(actions.setLanguage('de')).rejects.toMatchObject({ code: 'invalid_input' })
    expect(state.settings.language).toBe('fr')
  })

  it('draws the finished mark only for a tab that was not finished at the last look', () => {
    expect(arrivesDone('done', ['a@2'], [])).toBe(true)
    expect(arrivesDone('seen', ['a@2'], ['a@1'])).toBe(true)
    expect(arrivesDone('done', ['a@2', 'b@1'], ['b@1'])).toBe(true)
    expect(arrivesDone('done', ['a@2'], ['a@2'])).toBe(false)
    expect(arrivesDone('done', ['a@2'], ['a@2', 'b@1'])).toBe(false)
    expect(arrivesDone('working', ['a@2'], [])).toBe(false)
    expect(arrivesDone('waiting', ['a@2'], [])).toBe(false)
  })

  it('names the finished tabs of a line and of a machine, seen or not, the same after a failed tab is closed', async () => {
    const { state, actions } = await setup()
    const docs = sessionOf(state, 'm1', 'docs')
    expect(sessionFinished(state, 'm1', docs)).toEqual(['drv_docs_claude_1@1004'])
    actions.markSeen('m1', docs.tabs[0])
    expect(sessionFinished(state, 'm1', docs)).toEqual(['drv_docs_claude_1@1004'])
    const before = machineFinished(state, 'm1')
    expect(before).toContain('drv_docs_claude_1@1004')
    expect(machineState(state, 'm1')).toBe('failed')
    const billing = sessionOf(state, 'm1', 'billing')
    billing.tabs = billing.tabs.filter((tab) => tab.state?.name !== 'failed')
    expect(machineState(state, 'm1')).not.toBe('failed')
    expect(machineFinished(state, 'm1')).toEqual(before)
    actions.hide('m1', 'docs')
    expect(machineFinished(state, 'm1')).not.toContain('drv_docs_claude_1@1004')
    state.status.m1 = { state: 'error', error: { code: 'unreachable' } }
    expect(machineFinished(state, 'm1')).toEqual([])
  })

  it('previews a working tab that finishes at the second reading of its machine', async () => {
    const api = createMockBackend('states&finish')
    const names = async () => (await api.sessionsList('m8')).sessions.flatMap((session) => session.tabs.map((tab) => tab.state?.name))
    expect(await names()).toEqual(['working', 'done'])
    expect(await names()).toEqual(['done', 'done'])
  })
})
