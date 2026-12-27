import { describe, expect, it, vi } from 'vitest'
import { reactive } from 'vue'
import { createMockBackend } from '../../src/backend/mock'
import { normalizeError } from '../../src/shared/errors'
import { createFleetActions } from '../../src/stores/fleet'

function setup(search = '') {
  const state = reactive({
    ready: false,
    startupError: null,
    key: { state: 'missing' },
    machines: [],
    sessions: {},
    status: {},
    engine: {},
    selection: null,
    activeTab: {}
  })
  return { state, actions: createFleetActions(createMockBackend(search), state) }
}

function formOf({ label, host, port, user }) {
  return { label, host, port, user }
}

function counted(api, name) {
  const calls = []
  const working = api[name]
  api[name] = (...args) => {
    calls.push(args)
    return working(...args)
  }
  return calls
}

describe('fleet store', () => {
  it('loads machines and their sessions once the key is ready', async () => {
    const { state, actions } = setup()
    await actions.start()
    expect(state.ready).toBe(true)
    expect(state.machines).toHaveLength(3)
    expect(state.sessions.m1.map((session) => session.name)).toEqual(['api', 'web-front'])
    expect(state.status.m3.error.code).toBe('host_key_changed')
  })

  it('shows the machines without waiting for the slowest one to answer', async () => {
    const api = createMockBackend('')
    const answering = api.sessionsList
    let release
    api.sessionsList = (machineId) => (machineId === 'm2' ? new Promise((resolve) => (release = () => resolve([]))) : answering(machineId))
    const state = setup().state
    const actions = createFleetActions(api, state)
    const starting = actions.start()
    await vi.waitFor(() => expect(state.sessions.m1).toHaveLength(2))
    expect(state.ready).toBe(true)
    expect(state.machines).toHaveLength(3)
    expect(state.status.m2.state).toBe('loading')
    release()
    await starting
    expect(state.status.m2.state).toBe('ok')
  })

  it('tells a Windows server from what it announces, and assumes nothing when it does not answer', async () => {
    const { actions } = setup()
    expect(await actions.announcesWindows('windows.example.test', 22)).toBe(true)
    expect(await actions.announcesWindows('dev.example.test', 22)).toBe(false)
    const silenced = vi.spyOn(console, 'error').mockImplementation(() => {})
    expect(await actions.announcesWindows('down.example.test', 22)).toBeNull()
    silenced.mockRestore()
  })

  it('shows a key storage failure instead of offering a new key, and recovers on retry', async () => {
    const api = createMockBackend('')
    const working = api.keyStatus
    api.keyStatus = () => Promise.reject({ code: 'key_store', message: 'keychain not answering' })
    const state = setup().state
    const actions = createFleetActions(api, state)
    await actions.start()
    expect(state.startupError.code).toBe('key_store')
    expect(state.key.state).toBe('missing')
    expect(state.machines).toHaveLength(0)
    api.keyStatus = working
    await actions.start()
    expect(state.startupError).toBeNull()
    expect(state.key.state).toBe('ready')
  })

  it('does not contact machines while the key is locked', async () => {
    const { state, actions } = setup('?key=locked&storage=passphrase')
    await actions.start()
    expect(state.machines).toHaveLength(0)
    await expect(actions.unlockKey('nope')).rejects.toMatchObject({ code: 'bad_passphrase' })
    await actions.unlockKey('preview-passphrase')
    expect(state.machines).toHaveLength(3)
  })

  it('imports an existing key only when the replacement is asked for', async () => {
    const { state, actions } = setup()
    await actions.start()
    const before = state.key.publicKey
    const [, protectedKey] = await actions.listKeyCandidates()
    const request = { path: protectedKey.path, filePassphrase: '', passphrase: null, replace: false }
    await expect(actions.importKey(request)).rejects.toMatchObject({ code: 'key_exists' })
    await expect(actions.importKey({ ...request, replace: true })).rejects.toMatchObject({ code: 'key_file_locked' })
    expect(state.key.publicKey).toBe(before)
    await actions.importKey({ ...request, replace: true, filePassphrase: 'preview-passphrase' })
    expect(state.key.publicKey).not.toBe(before)
    expect(state.machines).toHaveLength(3)
  })

  it('gives a machine its own key, imported from a file when asked', async () => {
    const { state, actions } = setup()
    await actions.start()
    const selection = { choice: '+import', path: '/home/dev/.ssh/id_rsa', filePassphrase: '' }
    await expect(actions.resolveKey(selection)).rejects.toMatchObject({ code: 'key_file_locked' })
    const key = await actions.resolveKey({ ...selection, filePassphrase: 'preview-passphrase' })
    expect(key.name).toBe('id_rsa')
    const machine = state.machines.find((item) => item.id === 'm2')
    await actions.saveMachine({ machine, form: formOf(machine), selection: { choice: key.name } })
    expect(state.machines.find((machine) => machine.id === 'm2').key).toBe('id_rsa')
    expect((await actions.resolveKey({ choice: 'id_rsa' })).installCommand).toBe(key.installCommand)
    await expect(actions.resolveKey({ choice: 'gone' })).rejects.toMatchObject({ code: 'key_unknown' })
    expect((await actions.resolveKey({ choice: '' })).name).toBe('')
  })

  it('keeps no key when a machine is only checked', async () => {
    const { actions } = setup()
    await actions.start()
    const selection = { choice: '+import', path: '/home/dev/.ssh/id_ed25519', filePassphrase: '' }
    expect((await actions.previewKey(selection)).installCommand).toContain('authorized_keys')
    expect(await actions.listKeys()).toHaveLength(0)
    await actions.addMachineWithKey({ label: 'New', host: 'new.example.test', port: 22, user: 'dev' }, 'key', selection)
    expect((await actions.listKeys()).map((key) => key.name)).toEqual(['id_ed25519'])
  })

  it('renames a machine, and a session that stays selected', async () => {
    const { state, actions } = setup()
    await actions.start()
    await actions.renameMachine('m1', 'Forge')
    expect(state.machines[0].label).toBe('Forge')
    actions.select('m1', 'api')
    actions.selectTab('m1', 'api', 'drv_api_bash_2')
    await expect(actions.renameSession('m1', 'api', 'web-front')).rejects.toMatchObject({ code: 'session_exists' })
    await actions.renameSession('m1', 'api', 'backend')
    expect(state.selection).toEqual({ machineId: 'm1', session: 'backend' })
    expect(state.activeTab['m1/backend']).toBe('drv_backend_bash_2')
  })

  it('creates a session at once, selects its tab and clears the selection when it ends', async () => {
    const { state, actions } = setup()
    await actions.start()
    const session = await actions.addSession('m2')
    const first = session.tabs[0].tmuxName
    expect(first).toBe('drv_auto--1_bash_1')
    expect(state.selection).toEqual({ machineId: 'm2', session: 'auto--1' })
    expect(state.activeTab['m2/auto--1']).toBe(first)
    const second = await actions.addTab('m2', 'auto--1', 'claude')
    expect(state.activeTab['m2/auto--1']).toBe(second.tmuxName)
    await actions.killTab('m2', second.tmuxName)
    expect(state.activeTab['m2/auto--1']).toBe(first)
    await actions.killTab('m2', first)
    expect(state.selection).toBeNull()
  })

  it('opens a new tab from the tab being looked at', async () => {
    const api = createMockBackend('')
    const create = api.tabCreate
    const asked = []
    api.tabCreate = (...request) => {
      asked.push(request.slice(0, 4))
      return create(...request)
    }
    const state = setup().state
    const actions = createFleetActions(api, state)
    await actions.start()
    actions.select('m1', 'api')
    actions.selectTab('m1', 'api', 'drv_api_bash_2')
    await actions.addTab('m1', 'api', 'bash')
    expect(asked).toEqual([['m1', 'api', 'bash', 'drv_api_bash_2']])
  })

  it('keeps the label of an automatic session once it is renamed', async () => {
    const { state, actions } = setup()
    await actions.start()
    await actions.addSession('m2')
    expect(state.sessions.m2[0].label).toBe('dev')
    await actions.renameSession('m2', 'auto--1', 'docs')
    expect(state.sessions.m2.map((session) => [session.name, session.label])).toEqual([['docs', 'docs']])
    expect(state.activeTab['m2/docs']).toBe('drv_docs_bash_1')
  })

  it('keeps the selection when a machine only fails to answer', async () => {
    const { state, actions } = setup()
    await actions.start()
    actions.select('m1', 'api')
    state.status.m1 = { state: 'error', error: normalizeError({ code: 'unreachable' }) }
    actions.select('m1', 'api')
    expect(state.selection).toEqual({ machineId: 'm1', session: 'api' })
  })

  it('keeps the order given to machines and sessions, and the selection', async () => {
    const { state, actions } = setup()
    await actions.start()
    actions.select('m1', 'api')
    await actions.orderMachines(['m2', 'm1', 'm3'])
    await actions.orderSessions('m1', ['web-front', 'api'])
    await actions.refreshSessions('m1')
    expect(state.machines.map((machine) => machine.id)).toEqual(['m2', 'm1', 'm3'])
    expect(state.sessions.m1.map((session) => session.name)).toEqual(['web-front', 'api'])
    expect(state.selection).toEqual({ machineId: 'm1', session: 'api' })
  })

  it('shows the new order while it is being written, and restores it on failure', async () => {
    const api = createMockBackend('')
    let fail
    api.sessionsOrder = () => new Promise((resolve, reject) => (fail = reject))
    api.machinesOrder = () => Promise.reject({ code: 'io' })
    const state = setup().state
    const actions = createFleetActions(api, state)
    await actions.start()
    const names = () => state.sessions.m1.map((session) => session.name)
    const writing = actions.orderSessions('m1', ['web-front', 'api'])
    await actions.refreshSessions('m1')
    expect(names()).toEqual(['web-front', 'api'])
    fail({ code: 'unreachable' })
    await expect(writing).rejects.toMatchObject({ code: 'unreachable' })
    expect(names()).toEqual(['api', 'web-front'])
    await expect(actions.orderMachines(['m3', 'm2', 'm1'])).rejects.toMatchObject({ code: 'io' })
    expect(state.machines.map((machine) => machine.id)).toEqual(['m1', 'm2', 'm3'])
  })

  it('renames a tab, restores its default name when emptied, and refuses a bad one', async () => {
    const { state, actions } = setup()
    await actions.start()
    const title = () => state.sessions.m1[0].tabs[0].title
    await actions.renameTab('m1', 'drv_api_claude_1', "l'été")
    expect(title()).toBe("l'été")
    await expect(actions.renameTab('m1', 'drv_api_claude_1', 'a|b')).rejects.toMatchObject({ code: 'invalid_input' })
    expect(title()).toBe("l'été")
    await actions.renameTab('m1', 'drv_api_claude_1', '')
    expect(title()).toBe('')
  })

  it('removes a machine and what was selected on it', async () => {
    const { state, actions } = setup()
    await actions.start()
    actions.select('m1', 'api')
    await actions.removeMachine('m1')
    expect(state.machines.map((machine) => machine.id)).toEqual(['m2', 'm3'])
    expect(state.selection).toBeNull()
  })
})

describe('errors', () => {
  it('maps unknown failures to a generic code', () => {
    expect(normalizeError(new Error('boom')).code).toBe('unknown')
    expect(normalizeError({ code: 'auth_failed', message: 'x' }).code).toBe('auth_failed')
    expect(normalizeError('text').code).toBe('unknown')
  })

  it('retries once when asked twice, and says it is connecting meanwhile', async () => {
    const api = createMockBackend('?refused=1&latency=5')
    const calls = counted(api, 'machineReconnect')
    const { state } = setup()
    const actions = createFleetActions(api, state)
    await actions.start()
    expect(state.status.m4.error.code).toBe('auth_failed')
    const both = [actions.reconnect('m4'), actions.reconnect('m4')]
    expect(state.status.m4).toMatchObject({ state: 'loading', error: { code: 'auth_failed' } })
    await Promise.all(both)
    expect(calls).toHaveLength(1)
    expect(state.status.m4.state).toBe('error')
  })

  it('lists a machine again after a change made while it was being listed', async () => {
    const api = createMockBackend('')
    const calls = counted(api, 'sessionsList')
    const { state } = setup()
    const actions = createFleetActions(api, state)
    await actions.start()
    const before = calls.length
    await Promise.all([actions.refreshSessions('m1'), actions.refreshSessions('m1'), actions.refreshSessions('m1')])
    expect(calls.length - before).toBe(2)
  })

  it('renames a machine without contacting it', async () => {
    const api = createMockBackend('')
    const contacted = ['machineProbe', 'machineTest', 'sessionsList', 'machineReconnect'].map((name) => counted(api, name))
    const { state } = setup()
    const actions = createFleetActions(api, state)
    await actions.start()
    const before = contacted.map((calls) => calls.length)
    await actions.renameMachine('m1', 'Forge')
    expect(contacted.map((calls) => calls.length)).toEqual(before)
  })

  it('saves nothing and keeps no key when the test fails', async () => {
    const { state, actions } = setup()
    await actions.start()
    const selection = { choice: '+import', path: '/home/dev/.ssh/id_ed25519', filePassphrase: '' }
    const form = { label: 'New', host: 'refused.example.test', port: 22, user: 'dev' }
    await expect(actions.saveMachine({ form, hostKey: 'key', selection })).rejects.toMatchObject({ code: 'auth_failed' })
    expect(state.machines).toHaveLength(3)
    expect(await actions.listKeys()).toHaveLength(0)
    const saved = await actions.saveMachine({ form, hostKey: 'key', selection })
    expect(saved.key).toBe('id_ed25519')
    expect(state.status[saved.id].state).toBe('ok')
  })

  it('installs the engine only when asked, once, and lists the sessions of the machine after', async () => {
    const { state } = setup()
    const api = createMockBackend('notmux')
    const installs = counted(api, 'engineInstall')
    const actions = createFleetActions(api, state)
    await actions.start()
    expect(state.status.m6.error.code).toBe('tmux_missing')
    await actions.reconnect('m6')
    await actions.pollOnce()
    await actions.refreshSessions('m6')
    expect(installs).toEqual([])
    await Promise.all([actions.installEngine('m6'), actions.installEngine('m6')])
    expect(installs).toEqual([['m6']])
    expect(state.status.m6.state).toBe('ok')
    expect(state.engine.m6).toBeUndefined()
  })

  it('keeps the refusal of an install beside the machine', async () => {
    const reported = vi.spyOn(console, 'error').mockImplementation(() => {})
    const { state, actions } = setup()
    await actions.start()
    const form = { label: 'Arm', host: 'notmux-arm.example.test', port: 22, user: 'dev' }
    await expect(actions.saveMachine({ form, hostKey: 'key', selection: { choice: '' } })).rejects.toMatchObject({ code: 'tmux_missing' })
    expect(state.machines).toHaveLength(3)
    const saved = await actions.saveMachine({ form, hostKey: 'key', selection: { choice: '' }, withEngine: true })
    expect(state.machines).toHaveLength(4)
    expect(state.engine[saved.id]).toMatchObject({ installing: false, error: { code: 'engine_unsupported' } })
    expect(state.status[saved.id].error.code).toBe('tmux_missing')
    await actions.removeMachine(saved.id)
    expect(state.engine[saved.id]).toBeUndefined()
    reported.mockRestore()
  })

  it('forgets the refusal of an install once the machine lists its sessions or is edited', async () => {
    const { state, actions } = setup()
    await actions.start()
    const [first, second] = state.machines
    state.engine[first.id] = { installing: false, error: { code: 'engine_unsupported' } }
    state.engine[second.id] = { installing: true, error: null }
    await actions.refreshSessions(first.id)
    await actions.refreshSessions(second.id)
    expect(state.status[first.id].state).toBe('ok')
    expect(state.engine[first.id]).toBeUndefined()
    expect(state.engine[second.id]).toEqual({ installing: true, error: null })
    state.engine[first.id] = { installing: false, error: { code: 'engine_install_failed' } }
    await actions.saveMachine({ machine: first, form: { label: first.label, host: first.host, port: first.port, user: first.user }, hostKey: null, selection: { choice: '' } })
    expect(state.engine[first.id]).toBeUndefined()
  })

  it('adds a machine without tmux with the engine, and installs nothing on one that has tmux', async () => {
    const { state } = setup()
    const api = createMockBackend('')
    const installs = counted(api, 'engineInstall')
    const actions = createFleetActions(api, state)
    await actions.start()
    const bare = { label: 'Bare', host: 'notmux.example.test', port: 22, user: 'dev' }
    const saved = await actions.saveMachine({ form: bare, hostKey: 'key', selection: { choice: '' }, withEngine: true })
    expect(installs).toEqual([[saved.id]])
    expect(state.status[saved.id].state).toBe('ok')
    const full = { label: 'Full', host: 'full.example.test', port: 22, user: 'dev' }
    await actions.saveMachine({ form: full, hostKey: 'key', selection: { choice: '' }, withEngine: true })
    expect(installs).toHaveLength(1)
  })

  it('saves nothing once the dialog is closed', async () => {
    const { state, actions } = setup()
    await actions.start()
    const form = { label: 'New', host: 'new.example.test', port: 22, user: 'dev' }
    const saved = await actions.saveMachine({ form, hostKey: 'key', selection: { choice: '' }, cancelled: () => true })
    expect(saved).toBeNull()
    expect(state.machines).toHaveLength(3)
  })

  it('saves a new address with the host key that was trusted, and lists its sessions anew', async () => {
    const { state, actions } = setup()
    await actions.start()
    const machine = state.machines[0]
    const form = { ...formOf(machine), host: 'other.example.test' }
    await expect(actions.saveMachine({ machine, form, selection: { choice: '' } })).rejects.toMatchObject({ code: 'host_key_unknown' })
    expect(state.machines[0].host).toBe('dev.example.test')
    await actions.saveMachine({ machine, form, hostKey: 'other key', selection: { choice: '' } })
    expect(state.machines[0]).toMatchObject({ id: 'm1', host: 'other.example.test', hostKey: 'other key' })
    expect(state.status.m1.state).toBe('ok')
  })
})
