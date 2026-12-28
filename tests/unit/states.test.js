import { describe, expect, it, vi } from 'vitest'
import { reactive } from 'vue'
import { createMockBackend } from '../../src/backend/mock'
import { readSeen } from '../../src/shared/seen'
import { machineState, mostUrgent, nextWaiting, sessionState, stateLabelKey, tabState, waitingCount } from '../../src/shared/states'
import { createFleetActions } from '../../src/stores/fleet'

function memory() {
  const values = new Map()
  return { getItem: (key) => values.get(key) ?? null, setItem: (key, value) => values.set(key, value) }
}

function blank(storage) {
  return reactive({ ready: false, startupError: null, key: { state: 'missing' }, machines: [], sessions: {}, status: {}, engine: {}, windows: {}, selection: null, activeTab: {}, seen: readSeen(storage) })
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

function shown(state) {
  return [state.selection.machineId, state.activeTab[`${state.selection.machineId}/${state.selection.session}`]]
}

describe('session states', () => {
  it('orders states by urgency: waiting, failed, finished, working', () => {
    expect(mostUrgent(['working', 'done', null, 'failed', 'waiting'])).toBe('waiting')
    expect(mostUrgent(['working', 'done', 'failed'])).toBe('failed')
    expect(mostUrgent(['working', 'done'])).toBe('done')
    expect(mostUrgent(['working', null])).toBe('working')
    expect(mostUrgent([null])).toBe(null)
  })

  it('gives each tab its own state, and a session or a machine the most urgent one', async () => {
    const { state } = await setup()
    const api = sessionOf(state, 'm1', 'api')
    expect(api.tabs.map((tab) => tabState(state, 'm1', tab))).toEqual(['working', null, 'waiting', 'done'])
    expect(state.sessions.m1.map((session) => sessionState(state, 'm1', session))).toEqual(['waiting', 'waiting', 'done', 'failed', null])
    expect(['m1', 'm2', 'm3', 'm8', 'm9'].map((id) => machineState(state, id))).toEqual(['waiting', 'waiting', null, 'done', null])
  })

  it('ignores a word it does not know', async () => {
    const { state } = await setup()
    const tab = { tmuxName: 'drv_api_bash_9', state: { name: 'sleeping', kind: null, since: 1 } }
    expect(tabState(state, 'm1', tab)).toBe(null)
    expect(tabState(state, 'm1', { tmuxName: 'drv_api_bash_9' })).toBe(null)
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
    expect(machineState(state, 'm1')).toBe('waiting')
    expect(waitingCount(state)).toBe(waiting)
  })

  it('counts the sessions that wait, not their tabs', async () => {
    const { state } = await setup()
    expect(waitingCount(state)).toBe(3)
    sessionOf(state, 'm1', 'api').tabs[0].state = { name: 'waiting', kind: 'permission', since: 5 }
    expect(waitingCount(state)).toBe(3)
    expect(waitingCount((await setup('empty')).state)).toBe(0)
  })

  it('opens each waiting tab in turn, in the order of the sidebar, then starts again', async () => {
    const { state, actions } = await setup()
    expect(actions.openNextWaiting()).toEqual({ machineId: 'm1', session: 'api', tmuxName: 'drv_api_opencode_3' })
    expect(shown(state)).toEqual(['m1', 'drv_api_opencode_3'])
    actions.openNextWaiting()
    expect(shown(state)).toEqual(['m1', 'drv_web-front_opencode_1'])
    actions.openNextWaiting()
    expect(shown(state)).toEqual(['m2', 'drv_release_claude_1'])
    actions.openNextWaiting()
    expect(shown(state)).toEqual(['m1', 'drv_api_opencode_3'])
  })

  it('starts from the session on screen, and stays on the only one that waits', async () => {
    const { state, actions } = await setup()
    actions.select('m1', 'docs')
    actions.openNextWaiting()
    expect(shown(state)).toEqual(['m2', 'drv_release_claude_1'])
    const alone = await setup('')
    expect(waitingCount(alone.state)).toBe(1)
    alone.actions.openNextWaiting()
    alone.actions.openNextWaiting()
    expect(shown(alone.state)).toEqual(['m1', 'drv_web-front_opencode_1'])
    expect(nextWaiting((await setup('empty')).state)).toBe(null)
    expect((await setup('empty')).actions.openNextWaiting()).toBe(null)
  })
})

describe('a finished tab, once seen', () => {
  it('loses its mark, and only a finished tab can be seen', async () => {
    const { state, actions, storage } = await setup()
    const tests = tabOf(state, 'm1', 'drv_api_bash_4')
    actions.markSeen('m1', tests)
    actions.markSeen('m1', tabOf(state, 'm1', 'drv_api_opencode_3'))
    expect(tabState(state, 'm1', tests)).toBe(null)
    expect(tabState(state, 'm1', tabOf(state, 'm1', 'drv_api_opencode_3'))).toBe('waiting')
    expect(readSeen(storage)).toEqual({ 'm1/drv_api_bash_4': 1003 })
  })

  it('stays seen after a poll and after the application restarts', async () => {
    const first = await setup()
    first.actions.markSeen('m1', tabOf(first.state, 'm1', 'drv_docs_claude_1'))
    await first.actions.pollOnce()
    expect(sessionState(first.state, 'm1', sessionOf(first.state, 'm1', 'docs'))).toBe(null)
    const second = await setup('states', first.storage)
    expect(sessionState(second.state, 'm1', sessionOf(second.state, 'm1', 'docs'))).toBe(null)
    expect(sessionState(second.state, 'm8', sessionOf(second.state, 'm8', 'bench'))).toBe('done')
  })

  it('stays seen when its session is renamed', async () => {
    const { state, actions, storage } = await setup()
    actions.markSeen('m1', tabOf(state, 'm1', 'drv_docs_claude_1'))
    await actions.renameSession('m1', 'docs', 'manual')
    expect(readSeen(storage)).toEqual({ 'm1/drv_manual_claude_1': 1004 })
    expect(sessionState(state, 'm1', sessionOf(state, 'm1', 'manual'))).toBe(null)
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
