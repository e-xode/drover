import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { effectScope, nextTick, reactive, ref } from 'vue'
import { createMockBackend } from '../../src/backend/mock'
import { DEFAULT_NOTICES, NOTICE_STATES, arrivals, currentNotice, noticeDuration, readNoticeSettings, tabStamps, writeNoticeSettings } from '../../src/shared/notices'
import { readQuiet, writeQuiet } from '../../src/shared/quiet'
import { movingStates } from '../../src/shared/states'
import { useNoticeTimer } from '../../src/shared/useNoticeTimer'
import { createFleetActions } from '../../src/stores/fleet'

function memory(initial) {
  const values = new Map(initial)
  return { getItem: (key) => values.get(key) ?? null, setItem: (key, value) => values.set(key, value), removeItem: (key) => values.delete(key) }
}

async function setup(notice = '', storage = memory()) {
  const state = reactive({
    ready: false,
    startupError: null,
    key: { state: 'missing' },
    machines: [],
    sessions: {},
    status: {},
    engine: {},
    windows: {},
    selection: null,
    activeTab: {},
    seen: {},
    collapsed: [],
    hidden: [],
    peeked: [],
    quiet: readQuiet(storage),
    noticeSettings: readNoticeSettings(storage),
    notices: []
  })
  const api = createMockBackend(`states&notice=${notice}`)
  const actions = createFleetActions(api, state, storage)
  actions.start()
  await vi.waitFor(() => expect(state.status.m8?.state).toBe('ok'))
  return { state, actions, api, storage }
}

describe('notices of the sessions', () => {
  it('says nothing at start-up nor when the same list is read again', async () => {
    const { state, actions } = await setup()
    expect(currentNotice(state)).toBeNull()
    await actions.refreshSessions('m1')
    await actions.refreshSessions('m2')
    expect(state.notices).toEqual([])
  })

  it('names the session, its machine and the kind of wait', async () => {
    const { state, actions } = await setup('notes:waiting:question')
    await actions.refreshSessions('m1')
    expect(currentNotice(state)).toMatchObject({ state: 'waiting', label: 'notes', kind: 'question', count: 1, machines: ['Dev server'] })
    await actions.refreshSessions('m1')
    expect(state.notices).toHaveLength(1)
  })

  it('counts several sessions and puts the most urgent first', async () => {
    const { state, actions } = await setup('notes:waiting:question,docs:done,logs:failed')
    await actions.refreshSessions('m1')
    expect(currentNotice(state)).toMatchObject({ state: 'waiting', count: 2, target: { session: 'notes' } })
    await actions.refreshSessions('m2')
    expect(currentNotice(state)).toMatchObject({
      state: 'failed',
      count: 3,
      counts: [
        { name: 'failed', count: 1 },
        { name: 'waiting', count: 1 },
        { name: 'done', count: 1 }
      ],
      machines: ['Staging', 'Dev server'],
      target: { session: 'logs' }
    })
  })

  it('leaves alone the shown session, the hidden ones and the muted machines', async () => {
    const { state, actions } = await setup('notes:waiting:question,docs:done,logs:failed')
    actions.select('m1', 'notes')
    actions.hide('m1', 'docs')
    actions.setQuiet('m2', true)
    await actions.refreshSessions('m1')
    await actions.refreshSessions('m2')
    expect(state.notices).toEqual([])
    actions.select('m1', 'api')
    actions.setQuiet('m2', false)
    await actions.refreshSessions('m1')
    await actions.refreshSessions('m2')
    expect(state.notices).toEqual([])
  })

  it('follows the switches', async () => {
    const { state, actions } = await setup('notes:waiting:question,docs:done')
    actions.setNotices({ states: ['failed', 'done'] })
    await actions.refreshSessions('m1')
    expect(currentNotice(state)).toMatchObject({ state: 'done', label: 'docs', count: 1 })
    actions.setNotices({ shown: false })
    expect(currentNotice(state)).toBeNull()
  })

  it('goes away when its state no longer holds, its session is opened or its machine is lost', async () => {
    const { state, actions } = await setup('notes:waiting:question,notes:working::3,logs:failed')
    await actions.refreshSessions('m1')
    expect(currentNotice(state).label).toBe('notes')
    await actions.refreshSessions('m1')
    expect(currentNotice(state)).toBeNull()
    await actions.refreshSessions('m2')
    expect(currentNotice(state).label).toBe('logs')
    actions.linkLost('m2')
    expect(currentNotice(state)).toBeNull()

    const other = await setup('logs:failed')
    await other.actions.refreshSessions('m2')
    other.actions.select('m2', 'logs')
    other.actions.select('m1', 'api')
    expect(currentNotice(other.state)).toBeNull()
  })

  it('opens the session and its tab, and unfolds the machine', async () => {
    const { state, actions } = await setup('logs:failed')
    actions.fold('m2', true)
    await actions.refreshSessions('m2')
    expect(actions.openNotice()).toBe(true)
    expect(state.selection).toEqual({ machineId: 'm2', session: 'logs' })
    expect(state.activeTab['m2/logs']).toBe('drv_logs_bash_1')
    expect(state.collapsed).toEqual([])
    expect(state.notices).toEqual([])
    expect(actions.openNotice()).toBe(false)
  })

  it('says nothing for a session that was only renamed, and still follows it', async () => {
    const { state, actions, api } = await setup()
    await actions.renameSession('m1', 'billing', 'invoices')
    expect(state.notices).toEqual([])
    const listed = api.sessionsList
    api.sessionsList = async (machineId) => {
      const listing = await listed(machineId)
      listing.sessions.find((session) => session.name === 'invoices').tabs[0].state = { name: 'waiting', kind: 'auth', since: 9000 }
      return listing
    }
    await actions.refreshSessions('m1')
    expect(currentNotice(state)).toMatchObject({ label: 'invoices', kind: 'auth' })
  })

  it('forgets the silence of a machine that is removed', async () => {
    const { state, actions, storage } = await setup()
    actions.setQuiet('m2', true)
    expect(readQuiet(storage)).toEqual(['m2'])
    await actions.removeMachine('m2')
    expect(state.quiet).toEqual([])
    expect(readQuiet(storage)).toEqual([])
  })

  it('does not take a tab seen for the first time for a change', () => {
    const sessions = [{ name: 'api', tabs: [{ tmuxName: 'a', state: { name: 'waiting', since: 2 } }] }]
    expect(arrivals(undefined, 'm1', sessions)).toEqual([])
    expect(arrivals(new Map(), 'm1', sessions)).toEqual([])
    expect(arrivals(tabStamps(sessions), 'm1', sessions)).toEqual([])
    expect(arrivals(new Map([['a', 'waiting@1']]), 'm1', sessions)).toHaveLength(1)
  })

  it('moves the mark of the notice with the others', async () => {
    const { state } = await setup()
    state.machines = []
    expect(movingStates(state, 'waiting')).toEqual(['waiting'])
    expect(movingStates(state, 'done')).toEqual([])
    expect(movingStates(state)).toEqual([])
  })
})

describe('what this device keeps about notices', () => {
  it('tells of the three states until told otherwise', () => {
    expect(readNoticeSettings(memory())).toEqual(DEFAULT_NOTICES)
    const storage = memory()
    writeNoticeSettings({ shown: false, states: ['failed'] }, storage)
    expect(readNoticeSettings(storage)).toEqual({ shown: false, states: ['failed'] })
  })

  it('ignores what it cannot use', () => {
    const silenced = vi.spyOn(console, 'error').mockImplementation(() => {})
    expect(readNoticeSettings(memory([['drover.notices', 'nonsense']]))).toEqual(DEFAULT_NOTICES)
    expect(readNoticeSettings(memory([['drover.notices', 'null']]))).toEqual({ shown: true, states: NOTICE_STATES })
    expect(readNoticeSettings(memory([['drover.notices', '{"states":["done","other"]}']])).states).toEqual(['done'])
    expect(readQuiet(memory([['drover.quiet', 'nonsense']]))).toEqual([])
    const full = {
      setItem: () => {
        throw new Error('denied')
      }
    }
    expect(() => writeQuiet(['m1'], full)).not.toThrow()
    expect(() => writeNoticeSettings(DEFAULT_NOTICES, full)).not.toThrow()
    silenced.mockRestore()
  })
})

describe('how long a notice stays', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it('stays longer when something is asked of the user', () => {
    expect(noticeDuration([{ name: 'done' }])).toBe(5000)
    expect(noticeDuration([{ name: 'done' }, { name: 'waiting' }])).toBe(8000)
  })

  it('runs one timer while a notice is shown and none otherwise', async () => {
    const items = ref([])
    const close = vi.fn(() => (items.value = []))
    const silenced = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const scope = effectScope()
    scope.run(() => useNoticeTimer(items, close))
    silenced.mockRestore()
    expect(vi.getTimerCount()).toBe(0)
    items.value = [{ name: 'done' }]
    await nextTick()
    vi.advanceTimersByTime(3000)
    items.value = [{ name: 'done' }, { name: 'failed' }]
    await nextTick()
    expect(vi.getTimerCount()).toBe(1)
    vi.advanceTimersByTime(7999)
    expect(close).not.toHaveBeenCalled()
    vi.advanceTimersByTime(1)
    expect(close).toHaveBeenCalledOnce()
    await nextTick()
    expect(vi.getTimerCount()).toBe(0)
    scope.stop()
  })
})
