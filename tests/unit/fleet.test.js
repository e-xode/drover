import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { reactive } from 'vue'
import { createMockBackend } from '../../src/backend/mock'
import { errorKey, normalizeError } from '../../src/shared/errors'
import { readHidden } from '../../src/shared/hidden'
import { IMPORT_KEY } from '../../src/shared/keys'
import { DEFAULT_NOTICES } from '../../src/shared/notices'
import { draftId, draftOf, keepDraft } from '../../src/shared/prompt'
import { actions as windowActions, createFleetActions, fleet, startPolling, stopPolling } from '../../src/stores/fleet'

function memory() {
  const values = new Map()
  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value),
    removeItem: (key) => values.delete(key)
  }
}

function setup(search = '', storage = undefined, api = createMockBackend(search)) {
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
    hidden: readHidden(storage),
    peeked: [],
    quiet: [],
    noticeSettings: DEFAULT_NOTICES,
    dictationLanguage: 'auto',
    notices: [],
    resumes: 0,
    leftAt: 0
  })
  return { state, api, actions: createFleetActions(api, state, storage) }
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
  it('gives a machine a new status at each listing, which spoken replies follow', async () => {
    const { state, actions } = setup()
    await actions.start()
    const [machine] = state.machines
    await actions.refreshSessions(machine.id)
    const before = state.status[machine.id]
    await actions.refreshSessions(machine.id)
    expect(before.state).toBe('ok')
    expect(state.status[machine.id].state).toBe('ok')
    expect(state.status[machine.id]).not.toBe(before)
  })

  it('keeps the chosen dictation language on the device', () => {
    const storage = memory()
    const { state, actions } = setup('', storage)
    actions.setDictationLanguage('fr')
    expect(state.dictationLanguage).toBe('fr')
    expect(storage.getItem('drover.dictation')).toBe('fr')
  })

  it('keeps the silence and the longest time of a dictation', () => {
    const storage = memory()
    const { state, actions } = setup('', storage)
    state.dictationLimits = { silence: 6, longest: 300 }
    actions.setDictationLimits({ silence: 3 })
    actions.setDictationLimits({ longest: 600 })
    expect(state.dictationLimits).toEqual({ silence: 3, longest: 600 })
    expect(storage.getItem('drover.dictationLimits')).toBe('{"silence":3,"longest":600}')
  })

  it('keeps whether a voice stops a reading, and each check of the speakers', () => {
    const storage = memory()
    const { state, actions } = setup('', storage)
    state.interrupting = { on: false, checks: {} }
    actions.setInterrupting(true)
    actions.keepCheck('device|speakers|Example speakers', 'passed')
    actions.keepCheck('server|speakers|Example speakers', 'failed')
    expect(state.interrupting).toEqual({ on: true, checks: { 'device|speakers|Example speakers': 'passed', 'server|speakers|Example speakers': 'failed' } })
    expect(JSON.parse(storage.getItem('drover.interrupting'))).toEqual(state.interrupting)
  })

  it('tells whether any machine is kept, without the key and without contacting one', async () => {
    const kept = setup('?key=missing')
    const contacted = counted(kept.api, 'sessionsList')
    expect(await kept.actions.hasNoMachine()).toBe(false)
    expect(contacted).toEqual([])
    expect(await setup('?key=missing&empty').actions.hasNoMachine()).toBe(true)
  })

  it('does not say there is no machine when the list cannot be read', async () => {
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
    const { api, actions } = setup('?key=missing&empty')
    api.machinesList = () => Promise.reject({ code: 'config_invalid', message: 'unreadable' })
    expect(await actions.hasNoMachine()).toBe(false)
    expect(logged).toHaveBeenCalledTimes(1)
    logged.mockRestore()
  })

  it('loads machines and their sessions once the key is ready', async () => {
    const { state, actions } = setup()
    await actions.start()
    expect(state.ready).toBe(true)
    expect(state.machines).toHaveLength(3)
    expect(state.sessions.m1.map((session) => session.name)).toEqual(['api', 'web-front'])
    expect(state.status.m3.error.code).toBe('host_key_changed')
  })

  it('reads who speaks at start-up, and asks for the voice of the device only when a page needs it', async () => {
    const api = createMockBackend('?speech=device')
    const asked = vi.spyOn(api, 'speechDevice')
    const { state } = setup()
    const actions = createFleetActions(api, state)
    await actions.start()
    await vi.waitFor(() => expect(state.speech.voice).toBe('device'))
    expect(asked).not.toHaveBeenCalled()
    await actions.readSpeechDevice()
    expect([asked.mock.calls.length, state.speechDevice]).toEqual([1, true])
  })

  it('shows the machines without waiting for the slowest one to answer', async () => {
    const api = createMockBackend('')
    const answering = api.sessionsList
    let release
    api.sessionsList = (machineId) =>
      machineId === 'm2' ? new Promise((resolve) => (release = () => resolve({ sessions: [], engine: null }))) : answering(machineId)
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

  it('knows from its listing that a machine is Windows', async () => {
    const { state, actions } = setup('?windows')
    await actions.start()
    await actions.refreshSessions('m5')
    await actions.refreshSessions('m1')
    expect(state.windows.m5).toBe(true)
    expect(state.windows.m1).toBe(false)
  })

  it('offers to update an older engine on a Windows machine until it is installed', async () => {
    const { state, actions } = setup('?windows&outdated')
    await actions.start()
    await actions.refreshSessions('m5')
    expect(state.windows.m5).toBe(true)
    expect(state.status.m5.outdated).toBe(true)
    await actions.installEngine('m5')
    expect(state.status.m5.outdated).toBe(false)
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

  it('opens the application without a key once the step is skipped, and remembers it', async () => {
    const storage = memory()
    const first = setup('?key=missing', storage)
    await first.actions.start()
    expect(first.state.keySkipped).toBe(false)
    expect(first.state.machines).toHaveLength(0)
    await first.actions.skipKey()
    expect(first.state.keySkipped).toBe(true)
    expect(first.state.machines).toHaveLength(3)
    expect(first.state.status.m1.error.code).toBe('key_missing')

    const second = setup('?key=missing', storage)
    await second.actions.start()
    expect(second.state.keySkipped).toBe(true)
    expect(second.state.machines).toHaveLength(3)
  })

  it('remembers the choice to continue past an entry that is not a key, and leaves that entry alone', async () => {
    const storage = memory()
    const first = setup('?key=unreadable', storage)
    const written = [counted(first.api, 'keyCreate'), counted(first.api, 'keyImport'), counted(first.api, 'keyUnlock')]
    await first.actions.start()
    expect(first.state.keySkipped).toBe(false)
    expect(first.state.machines).toHaveLength(0)
    await first.actions.skipKey()
    expect(first.state.machines).toHaveLength(3)
    expect(first.state.key.state).toBe('unreadable')
    expect(written.flat()).toHaveLength(0)
    expect(storage.getItem('drover.keySkipped')).toBe('1')

    const second = setup('?key=unreadable', storage)
    await second.actions.start()
    expect(second.state.keySkipped).toBe(true)
    expect(second.state.key.state).toBe('unreadable')
    expect(second.state.machines).toHaveLength(3)
  })

  it('never asks again once the choice is made, whatever the key answers later', async () => {
    for (const [stored, search] of [
      ['1', '?key=unreadable'],
      ['missing', '?key=unreadable'],
      ['unreadable', '?key=missing']
    ]) {
      const storage = memory()
      storage.setItem('drover.keySkipped', stored)
      const { state, actions } = setup(search, storage)
      await actions.start()
      expect(state.keySkipped).toBe(true)
      expect(state.machines).toHaveLength(3)
      expect(storage.getItem('drover.keySkipped')).toBe(stored)
    }
  })

  it('forgets the choice once a Drover key answers, so that its loss is shown', async () => {
    const storage = memory()
    storage.setItem('drover.keySkipped', '1')
    const { actions } = setup('', storage)
    await actions.start()
    expect(storage.getItem('drover.keySkipped')).toBeNull()
  })

  it('keeps the choice when the phone first answers that the keys are closed', async () => {
    const storage = memory()
    storage.setItem('drover.keySkipped', 'missing')
    const api = createMockBackend('?key=missing')
    const missing = await api.keyStatus()
    api.keyStatus = () => Promise.resolve({ ...missing, state: 'locked', deviceLock: true })
    api.keyUnlock = () => Promise.resolve(missing)
    const state = setup().state
    await createFleetActions(api, state, storage).start()
    expect(state.keySkipped).toBe(true)
    expect(state.machines).toHaveLength(3)
    expect(storage.getItem('drover.keySkipped')).toBe('missing')
  })

  it('still passes a missing key skipped in an earlier version', async () => {
    const storage = memory()
    storage.setItem('drover.keySkipped', '1')
    const { state, actions } = setup('?key=missing', storage)
    await actions.start()
    expect(state.keySkipped).toBe(true)
  })

  it('opens directly once chosen, even while the keychain does not answer', async () => {
    const storage = memory()
    storage.setItem('drover.keySkipped', 'unreadable')
    const { state, actions } = setup('?key=down', storage)
    const silenced = vi.spyOn(console, 'error').mockImplementation(() => {})
    await actions.start()
    silenced.mockRestore()
    expect(state.keySkipped).toBe(true)
    expect(state.startupError).toBeNull()
    expect(state.keyError.code).toBe('key_store')
    expect(state.machines).toHaveLength(3)
  })

  it('keeps the failure on screen while it is asked again', async () => {
    const { state, api, actions } = setup('?key=down')
    await actions.start()
    const asking = api.keyStatus
    let seen = null
    api.keyStatus = () => {
      seen = { startupError: state.startupError?.code, keyError: state.keyError?.code }
      return asking()
    }
    await actions.start()
    expect(seen).toEqual({ startupError: 'key_store', keyError: 'key_store' })
  })

  it('forgets the skip once a key exists, created or imported', async () => {
    for (const [search, make] of [
      ['?key=missing', (actions) => actions.createKey(null)],
      ['?key=unreadable', (actions) => actions.createKey(null, true)],
      ['?key=unreadable', (actions) => actions.importKey({ path: '~/.ssh/id_ed25519', filePassphrase: '', passphrase: null, replace: true })]
    ]) {
      const storage = memory()
      const { state, actions } = setup(search, storage)
      await actions.start()
      await actions.skipKey()
      expect(storage.getItem('drover.keySkipped')).not.toBeNull()
      await make(actions)
      expect(state.key.state).toBe('ready')
      expect(state.status.m1.error).toBeNull()
      expect(storage.getItem('drover.keySkipped')).toBeNull()
    }
  })

  it('imports over an entry that is not a key only while it is still one, and never over a key that works', async () => {
    const request = { path: '~/.ssh/id_ed25519', filePassphrase: '', passphrase: null, replace: true }
    const { state, api, actions } = setup('?key=unreadable')
    await actions.start()
    await api.keyCreate(null, true)
    const imports = counted(api, 'keyImport')
    expect(state.key.state).toBe('unreadable')
    expect(state.machines).toHaveLength(0)
    await expect(actions.importKey(request, 'unreadable')).rejects.toMatchObject({ code: 'key_exists' })
    expect(imports).toHaveLength(0)
    expect(state.key.state).toBe('ready')
    expect(state.machines).toHaveLength(3)
    expect(state.status.m1.error).toBeNull()
    expect(state.keyRefusal).toMatchObject({ code: 'key_exists' })
    actions.dismissKeyRefusal()
    expect(state.keyRefusal).toBeNull()
    expect(state.key.publicKey).toContain('drover')

    const other = setup('?key=unreadable')
    await other.actions.start()
    await other.actions.importKey(request, 'unreadable')
    expect(other.state.key.state).toBe('ready')
  })

  it('skips a locked key for this run only', async () => {
    const storage = memory()
    const first = setup('?key=locked&storage=passphrase', storage)
    await first.actions.start()
    expect(first.state.keySkipped).toBe(false)
    expect(first.state.machines).toHaveLength(0)
    expect(storage.getItem('drover.keySkipped')).toBeNull()
    await first.actions.skipKey()
    expect(first.state.machines).toHaveLength(3)
    expect(storage.getItem('drover.keySkipped')).toBeNull()
  })

  it('remembers continuing without the key while its storage does not answer', async () => {
    const storage = memory()
    const { state, actions } = setup('?key=down', storage)
    await actions.start()
    expect(state.startupError.code).toBe('key_store')
    expect(state.keyError.code).toBe('key_store')
    await actions.skipKey()
    expect(state.startupError).toBeNull()
    expect(state.machines).toHaveLength(3)
    expect(storage.getItem('drover.keySkipped')).toBe('1')
    const silenced = vi.spyOn(console, 'error').mockImplementation(() => {})
    await expect(actions.refreshKey()).rejects.toMatchObject({ code: 'key_store' })
    silenced.mockRestore()
    expect(state.keyError.code).toBe('key_store')
  })

  it('replaces an unreadable key only when asked, and never a key that works', async () => {
    const { state, actions } = setup('?key=unreadable')
    await actions.start()
    expect(state.key.state).toBe('unreadable')
    await expect(actions.createKey(null)).rejects.toMatchObject({ code: 'key_exists' })
    await actions.createKey(null, true)
    expect(state.key.state).toBe('ready')
    expect(state.machines).toHaveLength(3)
    await expect(actions.createKey(null, true)).rejects.toMatchObject({ code: 'key_exists' })
  })

  it('reads the key again and loads the machines when it turns out to be there', async () => {
    const { state, api, actions } = setup('?key=missing')
    await actions.start()
    await api.keyCreate(null)
    await actions.refreshKey()
    expect(state.key.state).toBe('ready')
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

  it('keeps a session name as typed and follows the name the machine gives it', async () => {
    const storage = memory()
    const { state, actions } = setup('', storage)
    await actions.start()
    actions.select('m1', 'api')
    actions.selectTab('m1', 'api', 'drv_api_bash_2')
    await actions.hide('m1', 'api')
    await actions.renameSession('m1', 'api', 'E-xode.Back End')
    const written = 'e-xode-back-end'
    expect(state.sessions.m1.map((session) => [session.name, session.label])).toContainEqual([written, 'E-xode.Back End'])
    expect(state.selection).toEqual({ machineId: 'm1', session: written })
    expect(state.activeTab[`m1/${written}`]).toBe(`drv_${written}_bash_2`)
    expect(hiddenOn(state, 'm1')).toEqual([written])
  })

  it('keeps everything in place when only the shown name of a session changes', async () => {
    const { state, actions } = setup()
    await actions.start()
    actions.select('m1', 'api')
    actions.selectTab('m1', 'api', 'drv_api_bash_2')
    await actions.renameSession('m1', 'api', 'API')
    expect(state.sessions.m1.map((session) => [session.name, session.label])).toContainEqual(['api', 'API'])
    expect(state.selection).toEqual({ machineId: 'm1', session: 'api' })
    expect(state.activeTab['m1/api']).toBe('drv_api_bash_2')
  })

  it('deletes a session with its tabs, its hidden list and the selection', async () => {
    const { state, actions } = setup()
    await actions.start()
    actions.select('m1', 'api')
    await actions.hide('m1', 'api')
    actions.peek('m1', true)
    await actions.deleteSession('m1', 'api')
    expect(state.sessions.m1.map((session) => session.name)).toEqual(['web-front'])
    expect(state.peeked).toEqual([])
    expect(state.selection).toBeNull()
    expect(state.activeTab['m1/api']).toBeUndefined()
  })

  it('drops the text kept for the tabs of a deleted session, and no other', async () => {
    const { state, actions } = setup()
    await actions.start()
    const [deleted, other] = ['api', 'web-front'].map((name) => draftId('m1', state.sessions.m1.find((session) => session.name === name).tabs[0].tmuxName))
    keepDraft(deleted, 'said to the deleted one')
    keepDraft(other, 'said to the other one')
    await actions.deleteSession('m1', 'api')
    expect([draftOf(deleted), draftOf(other)]).toEqual(['', 'said to the other one'])
    keepDraft(other, '')
  })

  it('forgets a session that was deleted although the list was not saved, as any deleted one', async () => {
    const storage = memory()
    storage.setItem('drover.hidden', '["m1/api"]')
    const { state, actions, api } = setup('', storage)
    api.sessionHide = () => Promise.reject({ code: 'io' })
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
    await actions.start()
    actions.select('m1', 'api')
    actions.selectTab('m1', 'api', 'drv_api_bash_2')
    state.notices.push({ machineId: 'm1', session: 'api', tmuxName: 'drv_api_bash_2', name: 'done', since: 1 })
    const draft = draftId('m1', state.sessions.m1.find((session) => session.name === 'api').tabs[0].tmuxName)
    keepDraft(draft, 'said to the deleted one')
    const remove = api.sessionDelete
    api.sessionDelete = async (...words) => {
      await remove(...words)
      api.sessionsList = () => Promise.reject({ code: 'unreachable' })
      return Promise.reject({ code: 'engine_list_unsaved' })
    }
    await expect(actions.deleteSession('m1', 'api')).rejects.toMatchObject({ code: 'engine_list_unsaved' })
    expect(draftOf(draft)).toBe('')
    expect(readHidden(storage)).toEqual([])
    expect(state.notices.filter((item) => item.session === 'api')).toEqual([])
    expect(state.activeTab['m1/api']).toBeUndefined()
    expect(state.selection).toBeNull()
    expect(state.sessions.m1.map((session) => session.name)).toEqual(['web-front'])
    logged.mockRestore()
  })

  it('keeps a session that could not be deleted, and says why', async () => {
    const { state, actions, api } = setup()
    await actions.start()
    actions.select('m1', 'api')
    api.sessionDelete = () => Promise.reject({ code: 'engine_unreachable' })
    await expect(actions.deleteSession('m1', 'api')).rejects.toMatchObject({ code: 'engine_unreachable' })
    expect(state.sessions.m1.map((session) => session.name)).toEqual(['api', 'web-front'])
    expect(state.selection).toEqual({ machineId: 'm1', session: 'api' })
  })

  it('lists the machine again when a tab could not be closed or renamed', async () => {
    const { actions, api } = setup()
    await actions.start()
    const refuse = () => Promise.reject({ code: 'engine_not_lowered' })
    api.tabKill = refuse
    api.tabRename = refuse
    const listed = counted(api, 'sessionsList')
    await expect(actions.killTab('m1', 'drv_api_bash_2')).rejects.toMatchObject({ code: 'engine_not_lowered' })
    expect(listed).toEqual([['m1']])
    await expect(actions.renameTab('m1', 'drv_api_claude_1', 'Deploy')).rejects.toMatchObject({ code: 'engine_not_lowered' })
    expect(listed).toEqual([['m1'], ['m1']])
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

  it('keeps the latest session order while an earlier one is still being written', async () => {
    const api = createMockBackend('')
    const writes = []
    api.sessionsOrder = () => new Promise((resolve, reject) => writes.push({ resolve, reject }))
    const state = setup().state
    const actions = createFleetActions(api, state)
    await actions.start()
    const names = () => state.sessions.m1.map((session) => session.name)
    const first = actions.orderSessions('m1', ['web-front', 'api'])
    const second = actions.orderSessions('m1', ['api', 'web-front'])
    const third = actions.orderSessions('m1', ['web-front', 'api'])
    await vi.waitFor(() => expect(writes).toHaveLength(1))
    writes[0].reject({ code: 'unreachable' })
    await expect(first).rejects.toMatchObject({ code: 'unreachable' })
    expect(names()).toEqual(['web-front', 'api'])
    await vi.waitFor(() => expect(writes).toHaveLength(2))
    writes[1].resolve()
    await second
    expect(names()).toEqual(['web-front', 'api'])
    await vi.waitFor(() => expect(writes).toHaveLength(3))
    writes[2].resolve()
    await third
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

function hiddenOn(state, machineId) {
  return (state.sessions[machineId] || []).filter((session) => session.hidden).map((session) => session.name)
}

function hiddenBefore(...keys) {
  const storage = memory()
  storage.setItem('drover.hidden', JSON.stringify(keys))
  return storage
}

function refusing(search, storage) {
  const api = createMockBackend(search)
  const write = api.sessionHide
  const asked = []
  api.sessionHide = (...words) => {
    asked.push(words)
    return Promise.reject({ code: 'io' })
  }
  return { ...setup(search, storage, api), asked, write }
}

describe('hidden sessions', () => {
  afterEach(() => vi.restoreAllMocks())

  it('are kept on the machine, and every device that lists it sees them', async () => {
    const storage = memory()
    const first = setup('', storage)
    await first.actions.start()
    const second = setup('', memory(), first.api)
    await second.actions.start()
    await first.actions.hide('m1', 'api')
    await second.actions.refreshSessions('m1')
    expect(hiddenOn(second.state, 'm1')).toEqual(['api'])
    expect(readHidden(storage)).toEqual([])
    second.actions.peek('m1', true)
    await first.actions.unhide('m1', 'api')
    await second.actions.refreshSessions('m1')
    expect(hiddenOn(second.state, 'm1')).toEqual([])
    expect(second.state.peeked).toEqual([])
  })

  it('leave and return at once, whatever a listing read before the machine wrote it says', async () => {
    const { state, actions, api } = setup('', memory())
    await actions.start()
    const write = api.sessionHide
    let answer
    api.sessionHide = (...words) => new Promise((resolve) => (answer = () => resolve(write(...words))))
    const hiding = actions.hide('m1', 'api')
    expect(hiddenOn(state, 'm1')).toEqual(['api'])
    await actions.refreshSessions('m1')
    expect(hiddenOn(state, 'm1')).toEqual(['api'])
    answer()
    await hiding
    expect(hiddenOn(state, 'm1')).toEqual(['api'])
    expect(state.sessions.m1.map((session) => session.name)).toEqual(['api', 'web-front'])
  })

  it('return to what they were when the machine cannot write it, and say why', async () => {
    const { state, actions, api } = setup('', memory())
    await actions.start()
    await actions.hide('m1', 'web-front')
    api.sessionHide = () => Promise.reject({ code: 'engine_unreachable' })
    await expect(actions.hide('m1', 'api')).rejects.toMatchObject({ code: 'engine_unreachable' })
    await expect(actions.unhide('m1', 'web-front')).rejects.toMatchObject({ code: 'engine_unreachable' })
    expect(hiddenOn(state, 'm1')).toEqual(['web-front'])
    await actions.refreshSessions('m1')
    expect(hiddenOn(state, 'm1')).toEqual(['web-front'])
  })

  it('follow a rename, and stay where they are when the shown one is hidden', async () => {
    const { state, actions } = setup('', memory())
    await actions.start()
    actions.select('m1', 'api')
    await actions.hide('m1', 'api')
    expect(state.selection).toEqual({ machineId: 'm1', session: 'api' })
    await actions.renameSession('m1', 'api', 'backend')
    expect(hiddenOn(state, 'm1')).toEqual(['backend'])
    expect(state.selection).toEqual({ machineId: 'm1', session: 'backend' })
  })

  it('fold their list again when the last one returns to the column', async () => {
    const { state, actions } = setup('', memory())
    await actions.start()
    actions.hide('m1', 'api')
    actions.hide('m1', 'web-front')
    actions.peek('m1', true)
    actions.unhide('m1', 'api')
    expect(state.peeked).toEqual(['m1'])
    await actions.unhide('m1', 'web-front')
    expect(state.peeked).toEqual([])
  })

  it('kept on this device by an earlier version are handed to their machine, then erased here', async () => {
    const storage = hiddenBefore('m1/api', 'm1/gone', 'm3/nightly')
    const { state, actions, api } = setup('', storage)
    const written = counted(api, 'sessionHide')
    await actions.start()
    expect(hiddenOn(state, 'm1')).toEqual(['api'])
    await vi.waitFor(() => expect(readHidden(storage)).toEqual(['m3/nightly']))
    expect(written).toEqual([['m1', 'api', true]])
    const other = setup('', memory(), api)
    await other.actions.start()
    expect(hiddenOn(other.state, 'm1')).toEqual(['api'])
  })

  it('stay hidden here while their machine cannot take them, without being asked again at each listing', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const storage = hiddenBefore('m1/api')
    const { state, actions, api, asked, write } = refusing('', storage)
    await actions.start()
    await actions.pollOnce()
    await actions.pollOnce()
    expect(asked).toEqual([['m1', 'api', true]])
    expect(hiddenOn(state, 'm1')).toEqual(['api'])
    expect(readHidden(storage)).toEqual(['m1/api'])
    api.sessionHide = write
    await actions.unhide('m1', 'api')
    expect(hiddenOn(state, 'm1')).toEqual([])
    expect(readHidden(storage)).toEqual([])
  })

  it('are erased here once their machine lists them hidden, even when its answer was lost', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const storage = hiddenBefore('m1/api')
    const api = createMockBackend('')
    const write = api.sessionHide
    api.sessionHide = async (...words) => {
      await write(...words)
      return Promise.reject({ code: 'timeout' })
    }
    const { state, actions } = setup('', storage, api)
    await actions.start()
    await vi.waitFor(async () => {
      await actions.refreshSessions('m1')
      expect(readHidden(storage)).toEqual([])
    })
    expect(hiddenOn(state, 'm1')).toEqual(['api'])
    await write('m1', 'api', false)
    await actions.refreshSessions('m1')
    expect(hiddenOn(state, 'm1')).toEqual([])
  })

  it('already hidden on the machine are only erased here', async () => {
    const api = createMockBackend('')
    await api.sessionHide('m1', 'api', true)
    const written = counted(api, 'sessionHide')
    const storage = hiddenBefore('m1/api')
    const { actions } = setup('', storage, api)
    await actions.start()
    expect(readHidden(storage)).toEqual([])
    expect(written).toEqual([])
  })

  it('kept here are neither sent nor dropped while a machine does not answer or its engine refuses', async () => {
    const storage = hiddenBefore('m1/api', 'm1/gone')
    const { state, actions, api } = setup('', storage)
    const written = counted(api, 'sessionHide')
    const listing = api.sessionsList
    api.sessionsList = async () => ({ sessions: [], engine: { code: 'engine_unreachable' } })
    await actions.start()
    api.sessionsList = () => Promise.reject({ code: 'timeout' })
    await actions.pollOnce()
    expect(readHidden(storage)).toEqual(['m1/api', 'm1/gone'])
    expect(written).toEqual([])
    api.sessionsList = listing
    await actions.refreshSessions('m1')
    await vi.waitFor(() => expect(readHidden(storage)).toEqual([]))
    expect(hiddenOn(state, 'm1')).toEqual(['api'])
  })

  it('are handed to a machine that still asks for the engine, which keeps every unlisted name', async () => {
    const storage = hiddenBefore('m7/api', 'm7/elsewhere')
    const { state, actions } = setup('engine=engine_required', storage)
    await actions.start()
    await vi.waitFor(() => expect(readHidden(storage)).toEqual(['m7/elsewhere']))
    expect(hiddenOn(state, 'm7')).toEqual(['api'])
  })

  it('kept here leave with their machine, and a session created here is never born hidden', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const storage = hiddenBefore('m1/api', 'm2/auto--1')
    const { state, actions } = refusing('', storage)
    await actions.start()
    await actions.addSession('m2')
    expect(state.hidden).toEqual(['m1/api'])
    expect(hiddenOn(state, 'm2')).toEqual([])
    const [machine] = state.machines
    await actions.saveMachine({ machine, form: { ...formOf(machine), label: 'Forge' }, selection: { choice: '' } })
    expect(readHidden(storage)).toEqual(['m1/api'])
    const renamed = state.machines[0]
    await actions.saveMachine({ machine: renamed, form: { ...formOf(renamed), user: 'other' }, selection: { choice: '' } })
    expect(readHidden(storage)).toEqual([])
  })

  it('kept here leave with a removed machine', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const storage = hiddenBefore('m1/api')
    const { actions } = refusing('', storage)
    await actions.start()
    await actions.removeMachine('m1')
    expect(readHidden(storage)).toEqual([])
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
    expect(state.status.m6).toMatchObject({ state: 'ok', needs: { code: 'engine_required' } })
    await actions.reconnect('m6')
    await actions.pollOnce()
    await actions.refreshSessions('m6')
    await expect(actions.addSession('m6')).rejects.toMatchObject({ code: 'engine_required' })
    expect(installs).toEqual([])
    await Promise.all([actions.installEngine('m6'), actions.installEngine('m6')])
    expect(installs).toEqual([['m6']])
    expect(state.status.m6).toMatchObject({ state: 'ok', error: null, needs: null })
    expect(state.engine.m6).toBeUndefined()
  })

  it('keeps the tmux sessions of a machine that still lacks the engine usable', async () => {
    const { state, actions } = setup('?engine=engine_required')
    await actions.start()
    expect(state.status.m7.state).toBe('ok')
    expect(state.sessions.m7.map((session) => session.name)).toEqual(['api', 'docs'])
    actions.select('m7', 'api')
    await expect(actions.addTab('m7', 'api', 'bash')).rejects.toMatchObject({ code: 'engine_required' })
    await actions.renameSession('m7', 'docs', 'notes')
    await actions.killTab('m7', 'drv_api_claude_1')
    expect(state.sessions.m7.map((session) => [session.name, session.tabs.length])).toEqual([
      ['api', 1],
      ['notes', 1]
    ])
    expect(state.selection).toEqual({ machineId: 'm7', session: 'api' })
  })

  it('keeps the refusal of an install beside the machine, through the next polls', async () => {
    const reported = vi.spyOn(console, 'error').mockImplementation(() => {})
    const { state, actions } = setup('?install=fail')
    await actions.start()
    const form = { label: 'Bare', host: 'notmux.example.test', port: 22, user: 'dev' }
    await expect(actions.saveMachine({ form, hostKey: 'key', selection: { choice: '' } })).rejects.toMatchObject({ code: 'engine_required' })
    expect(state.machines).toHaveLength(3)
    const saved = await actions.saveMachine({ form, hostKey: 'key', selection: { choice: '' }, withEngine: true })
    expect(state.machines).toHaveLength(4)
    await actions.pollOnce()
    await actions.refreshSessions(saved.id)
    expect(state.engine[saved.id]).toMatchObject({ installing: false, error: { code: 'engine_install_failed' } })
    expect(state.status[saved.id].needs.code).toBe('engine_required')
    await actions.removeMachine(saved.id)
    expect(state.engine[saved.id]).toBeUndefined()
    reported.mockRestore()
  })

  it('offers no engine on a system it does not exist for', async () => {
    const api = createMockBackend('')
    const installs = counted(api, 'engineInstall')
    const { state } = setup()
    const actions = createFleetActions(api, state)
    await actions.start()
    const form = { label: 'Arm', host: 'notmux-arm.example.test', port: 22, user: 'dev' }
    await expect(actions.saveMachine({ form, hostKey: 'key', selection: { choice: '' }, withEngine: true })).rejects.toMatchObject({ code: 'tmux_missing' })
    expect(state.machines).toHaveLength(3)
    expect(installs).toEqual([])
  })

  it.each(['engine_lost', 'engine_version', 'engine_unreachable', 'engine_unsafe'])(
    'keeps polling a machine that says %s, without dropping an engine tab it knows',
    async (code) => {
      const api = createMockBackend('')
      const listing = api.sessionsList
      let refusal = null
      let index = 3
      api.sessionsList = async (machineId) => {
        const listed = await listing(machineId)
        if (machineId !== 'm1' || !refusal) {
          return listed
        }
        const tmux = { tmuxName: `drv_api_bash_${index}`, kind: 'bash', index, attached: false, idleSeconds: 90, title: '', directory: '/srv', engine: false }
        return { sessions: [{ name: 'api', label: 'api', tabs: [tmux] }], engine: { code: refusal } }
      }
      const state = setup().state
      const actions = createFleetActions(api, state)
      await actions.start()
      actions.select('m1', 'web-front')
      const shown = () => state.sessions.m1.map((session) => [session.name, session.tabs.map((tab) => tab.index)])
      refusal = code
      await actions.refreshSessions('m1')
      expect(state.status.m1).toMatchObject({ state: 'ok', error: null, needs: { code } })
      expect(shown()).toEqual([
        ['api', [1, 2, 3]],
        ['web-front', [1]]
      ])
      index = 4
      await actions.pollOnce()
      expect(shown()).toEqual([
        ['api', [1, 2, 4]],
        ['web-front', [1]]
      ])
      expect(state.selection).toEqual({ machineId: 'm1', session: 'web-front' })
      refusal = null
      await actions.pollOnce()
      expect(state.status.m1.needs).toBeFalsy()
      expect(state.sessions.m1[0].tabs.map((tab) => tab.index)).toEqual([1, 2])
    }
  )

  it('shows no state on an engine tab it can no longer refresh', async () => {
    const api = createMockBackend('')
    const listing = api.sessionsList
    let refusal = null
    api.sessionsList = async (machineId) => {
      if (machineId !== 'm1' || !refusal) {
        return listing(machineId)
      }
      const tmux = { tmuxName: 'drv_api_bash_3', kind: 'bash', index: 3, attached: false, idleSeconds: 5, title: '', directory: '/srv', engine: false }
      return { sessions: [{ name: 'api', label: 'api', tabs: [tmux] }], engine: { code: refusal } }
    }
    const state = setup().state
    const actions = createFleetActions(api, state)
    await actions.start()
    const stated = () => state.sessions.m1.flatMap((session) => session.tabs).filter((tab) => tab.state)
    expect(stated().map((tab) => tab.tmuxName)).toEqual(['drv_api_claude_1', 'drv_web-front_opencode_1'])
    refusal = 'engine_unreachable'
    await actions.refreshSessions('m1')
    expect(state.sessions.m1.flatMap((session) => session.tabs)).toHaveLength(4)
    expect(stated()).toEqual([])
  })

  it('keeps polling a machine whose engine file cannot run, so that its tmux sessions stay current', async () => {
    const api = createMockBackend('')
    const listing = api.sessionsList
    let tabs = null
    api.sessionsList = async (machineId) => {
      if (machineId !== 'm1' || !tabs) {
        return listing(machineId)
      }
      return { sessions: tabs.length ? [{ name: 'api', label: 'api', tabs }] : [], engine: { code: 'engine_unusable' } }
    }
    const state = setup().state
    const actions = createFleetActions(api, state)
    await actions.start()
    tabs = [{ tmuxName: 'drv_api_bash_3', kind: 'bash', index: 3, attached: false, idleSeconds: 90, title: '', directory: '/srv', engine: false }]
    await actions.refreshSessions('m1')
    expect(state.status.m1).toMatchObject({ state: 'ok', error: null, needs: { code: 'engine_unusable' } })
    tabs = []
    await actions.pollOnce()
    expect(state.sessions.m1).toEqual([])
  })

  it.each(['engine_required', 'engine_unusable'])('lists only what the machine lists when it says %s, since no engine session runs', async (code) => {
    const api = createMockBackend('')
    const listing = api.sessionsList
    let refusal = null
    api.sessionsList = async (machineId) => (refusal ? { sessions: [], engine: { code: refusal } } : listing(machineId))
    const state = setup().state
    const actions = createFleetActions(api, state)
    await actions.start()
    refusal = code
    await actions.refreshSessions('m1')
    expect(state.sessions.m1).toEqual([])
  })

  it('saves an edit of a machine that lacks the engine, without installing it', async () => {
    const { state } = setup()
    const api = createMockBackend('notmux')
    const installs = counted(api, 'engineInstall')
    const actions = createFleetActions(api, state)
    await actions.start()
    const machine = state.machines.find((item) => item.id === 'm6')
    await actions.saveMachine({ machine, form: { ...formOf(machine), user: 'other' }, selection: { choice: '' } })
    expect(state.machines.find((item) => item.id === 'm6').user).toBe('other')
    expect(state.status.m6.needs.code).toBe('engine_required')
    expect(installs).toEqual([])
  })

  it('forgets the refusal of an install once the engine is there or the machine is edited', async () => {
    const { state, actions } = setup('?engine=engine_required')
    await actions.start()
    const [first, second] = state.machines
    state.engine[first.id] = { installing: false, error: { code: 'engine_unsupported' } }
    state.engine[second.id] = { installing: true, error: null }
    state.engine.m7 = { installing: false, error: { code: 'engine_install_failed' } }
    await actions.refreshSessions(first.id)
    await actions.refreshSessions(second.id)
    await actions.refreshSessions('m7')
    expect(state.engine[first.id]).toBeUndefined()
    expect(state.engine[second.id]).toEqual({ installing: true, error: null })
    expect(state.engine.m7.error.code).toBe('engine_install_failed')
    const machine = state.machines.find((item) => item.id === 'm7')
    await actions.saveMachine({ machine, form: formOf(machine), hostKey: null, selection: { choice: '' } })
    expect(state.engine.m7).toBeUndefined()
  })

  it('adds a machine that lacks the engine with it, and installs nothing where it is not needed', async () => {
    const { state } = setup()
    const api = createMockBackend('')
    const installs = counted(api, 'engineInstall')
    const actions = createFleetActions(api, state)
    await actions.start()
    const bare = { label: 'Bare', host: 'notmux.example.test', port: 22, user: 'dev' }
    const saved = await actions.saveMachine({ form: bare, hostKey: 'key', selection: { choice: '' }, withEngine: true })
    expect(installs).toEqual([[saved.id]])
    expect(state.status[saved.id].needs).toBeNull()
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

describe('link of a machine', () => {
  function timed(search) {
    const api = createMockBackend(search)
    const lists = counted(api, 'sessionsList')
    const { state } = setup()
    const clock = { now: 0 }
    const actions = createFleetActions(api, state, undefined, () => clock.now)
    const asked = (machineId) => lists.filter(([id]) => id === machineId).length
    const pollAt = (now) => {
      clock.now = now
      return actions.pollOnce()
    }
    return { state, actions, asked, pollAt }
  }

  it('keeps the sessions of a machine that stops answering, and tries it again alone 5, 10 then 20 seconds apart', async () => {
    const { state, actions, asked, pollAt } = timed('?lost=1')
    await actions.start()
    actions.select('m11', 'project-api')
    await pollAt(0)
    expect(state.status.m11).toMatchObject({ state: 'error', error: { code: 'timeout' } })
    expect(state.sessions.m11).toHaveLength(3)
    expect(state.selection).toEqual({ machineId: 'm11', session: 'project-api' })
    expect(asked('m11')).toBe(2)
    await pollAt(2000)
    expect(asked('m11')).toBe(2)
    await pollAt(5000)
    expect(asked('m11')).toBe(3)
    await pollAt(10000)
    expect(asked('m11')).toBe(3)
    await pollAt(15000)
    expect(asked('m11')).toBe(4)
    await pollAt(30000)
    expect(asked('m11')).toBe(4)
    await pollAt(35000)
    expect(asked('m11')).toBe(5)
  })

  it('starts no other attempt while one is pending, and waits from its failure', async () => {
    const api = createMockBackend('?lost=1')
    const working = api.sessionsList
    const pending = []
    let slow = false
    const calls = []
    api.sessionsList = (machineId) => {
      if (machineId !== 'm11') {
        return working(machineId)
      }
      calls.push(machineId)
      return slow ? new Promise((resolve, reject) => pending.push(reject)) : working(machineId)
    }
    const { state } = setup()
    const clock = { now: 0 }
    const actions = createFleetActions(api, state, undefined, () => clock.now)
    const tick = (now) => {
      clock.now = now
      return actions.pollOnce()
    }
    await actions.start()
    slow = true
    const first = tick(0)
    tick(5000)
    tick(10000)
    clock.now = 12000
    expect(calls).toHaveLength(2)
    pending[0]({ code: 'timeout', message: '' })
    await first
    expect(state.status.m11.error.code).toBe('timeout')
    tick(13000)
    expect(calls).toHaveLength(2)
    const second = tick(15000)
    expect(calls).toHaveLength(3)
    tick(20000)
    tick(25000)
    tick(30000)
    clock.now = 32000
    pending[1]({ code: 'timeout', message: '' })
    await second
    tick(35000)
    tick(39000)
    expect(calls).toHaveLength(3)
    tick(40000)
    expect(calls).toHaveLength(4)
  })

  it('never tries alone a machine that refused the key or whose host key changed', async () => {
    const { state, actions, asked, pollAt } = timed('?refused=1')
    await actions.start()
    expect(state.status.m4.error.code).toBe('auth_failed')
    expect(state.status.m3.error.code).toBe('host_key_changed')
    await pollAt(5000)
    await pollAt(600000)
    expect([asked('m4'), asked('m3')]).toEqual([1, 1])
  })

  it('does not wait longer for failures that arrive while it is already waiting', async () => {
    const { actions, asked, pollAt } = timed('?lost=1')
    await actions.start()
    await pollAt(0)
    for (let failure = 0; failure < 4; failure += 1) {
      await actions.refreshSessions('m11')
    }
    const before = asked('m11')
    await pollAt(2000)
    expect(asked('m11')).toBe(before)
    await pollAt(5000)
    expect(asked('m11')).toBe(before + 1)
  })

  it('lists a machine that came back at every tick again', async () => {
    const { state, actions, asked, pollAt } = timed('?lost=back')
    await actions.start()
    await pollAt(0)
    await pollAt(5000)
    expect(state.status.m11.state).toBe('error')
    await pollAt(15000)
    expect(state.status.m11).toMatchObject({ state: 'ok', error: null })
    await pollAt(20000)
    await pollAt(25000)
    expect(asked('m11')).toBe(6)
  })

  it('tries again at once when asked, and waits from the start after that', async () => {
    const { state, actions, asked, pollAt } = timed('?lost=1')
    await actions.start()
    await pollAt(0)
    await pollAt(5000)
    await pollAt(8000)
    expect(asked('m11')).toBe(3)
    await actions.reconnect('m11')
    expect(asked('m11')).toBe(4)
    expect(state.status.m11.state).toBe('error')
    await pollAt(13000)
    expect(asked('m11')).toBe(5)
  })

  it('says of a machine that its engine could not save the list', async () => {
    const { state, actions, pollAt } = timed('?unsaved=1')
    await actions.start()
    await pollAt(0)
    const unsaved = Object.values(state.status).filter((status) => status.unsaved)
    expect(unsaved.length).toBeGreaterThan(0)
    expect(Object.values(state.status).some((status) => status.state === 'ok' && !status.unsaved)).toBe(true)
  })

  it('shows a machine that is only slow as busy, with nothing lost and nothing red', async () => {
    const { state, actions, asked, pollAt } = timed('?busy=1&outdated=1')
    await actions.start()
    actions.select('m12', 'project-web')
    await pollAt(0)
    expect(state.status.m12).toEqual({ state: 'busy', error: null, needs: null, outdated: false })
    expect(state.sessions.m12).toHaveLength(3)
    expect(state.selection).toEqual({ machineId: 'm12', session: 'project-web' })
    await pollAt(2000)
    expect(asked('m12')).toBe(2)
    await pollAt(5000)
    expect(asked('m12')).toBe(3)
  })

  it('marks a machine lost as soon as one of its terminals says so, and leaves a more precise failure alone', async () => {
    const { state, actions } = setup('?refused=1')
    await actions.start()
    actions.linkLost('m1')
    expect(state.status.m1).toEqual({ state: 'error', error: { code: 'link_lost', message: '' } })
    expect(state.sessions.m1).toHaveLength(2)
    actions.linkLost('m4')
    expect(state.status.m4.error.code).toBe('auth_failed')
    await actions.refreshSessions('m1')
    expect(state.status.m1.state).toBe('ok')
  })
})

describe('a machine that stays away', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => {
    vi.useRealTimers()
    vi.restoreAllMocks()
  })

  it('is said to be offline 20 seconds after the first failure, and no longer once it answers', async () => {
    const { state, actions } = setup('?lost=1')
    await actions.start()
    await actions.refreshSessions('m11')
    expect(state.status.m11.settled).toBeUndefined()
    await vi.advanceTimersByTimeAsync(15000)
    await actions.refreshSessions('m11')
    expect(state.status.m11.settled).toBeUndefined()
    await vi.advanceTimersByTimeAsync(5000)
    expect(state.status.m11.settled).toBe(true)
    await actions.refreshSessions('m11')
    expect(state.status.m11.settled).toBe(true)
    await actions.reconnect('m11')
    expect(state.status.m11.settled).toBe(true)
    actions.linkLost('m1')
    await actions.refreshSessions('m1')
    await vi.advanceTimersByTimeAsync(30000)
    expect(state.status.m1).toMatchObject({ state: 'ok' })
    expect(state.status.m1.settled).toBeUndefined()
  })

  it('is looked for again on return, without waiting and calm again', async () => {
    const { state, api, actions } = setup('?lost=1')
    const lists = counted(api, 'sessionsList')
    const checks = counted(api, 'machineCheck')
    const reconnects = counted(api, 'machineReconnect')
    await actions.start()
    await actions.refreshSessions('m11')
    await vi.advanceTimersByTimeAsync(20000)
    expect(state.status.m11.settled).toBe(true)
    lists.length = 0

    await actions.resumed()

    expect(state.resumes).toBe(1)
    expect(state.status.m11.settled).toBeUndefined()
    expect(lists.map(([id]) => id).sort()).toEqual(['m1', 'm11', 'm2'])
    expect(checks.map(([id]) => id).sort()).toEqual(['m1', 'm2'])
    expect(reconnects).toEqual([])
    await vi.advanceTimersByTimeAsync(20000)
    expect(state.status.m11.settled).toBe(true)
  })

  it('checks a link before it lists the machine', async () => {
    const { api, actions } = setup()
    await actions.start()
    const asked = []
    const check = api.machineCheck
    const list = api.sessionsList
    api.machineCheck = async (id) => {
      await check(id)
      asked.push(`checked ${id}`)
    }
    api.sessionsList = (id) => {
      asked.push(`listed ${id}`)
      return list(id)
    }

    await actions.resumed()

    expect(asked.indexOf('checked m1')).toBeLessThan(asked.indexOf('listed m1'))
  })

  it('never asks anything of a machine that refused, whose host key changed, or of this computer', async () => {
    const { state, api, actions } = setup('?refused=1')
    await actions.start()
    await actions.addLocalMachine('Here')
    const lists = counted(api, 'sessionsList')
    const checks = counted(api, 'machineCheck')
    const reconnects = counted(api, 'machineReconnect')

    await actions.resumed()

    const contacted = [...lists, ...checks].map(([id]) => id)
    expect(contacted).not.toContain('m3')
    expect(contacted).not.toContain('m4')
    expect(contacted).not.toContain(state.machines.find((machine) => machine.local).id)
    expect(reconnects).toEqual([])
  })

  it('is looked for again when the window slept through ticks, shows again or finds the network', async () => {
    const page = Object.assign(new EventTarget(), { visibilityState: 'visible' })
    const network = new EventTarget()
    vi.stubGlobal('document', page)
    vi.stubGlobal('window', network)
    const resumed = vi.spyOn(windowActions, 'resumed').mockImplementation(async () => {})
    const polled = vi.spyOn(windowActions, 'pollOnce').mockImplementation(async () => {})
    const see = (visibility) => {
      page.visibilityState = visibility
      page.dispatchEvent(new Event('visibilitychange'))
    }

    startPolling()
    await vi.advanceTimersByTimeAsync(5000)
    expect([polled.mock.calls.length, resumed.mock.calls.length]).toEqual([1, 0])
    vi.setSystemTime(Date.now() + 60000)
    await vi.advanceTimersByTimeAsync(5000)
    expect([polled.mock.calls.length, resumed.mock.calls.length]).toEqual([1, 1])
    see('hidden')
    network.dispatchEvent(new Event('online'))
    await vi.advanceTimersByTimeAsync(30000)
    expect([polled.mock.calls.length, resumed.mock.calls.length]).toEqual([1, 1])
    expect(fleet.leftAt).toBeGreaterThan(0)
    see('visible')
    network.dispatchEvent(new Event('online'))
    expect(resumed.mock.calls.length).toBe(3)
    stopPolling()
    see('visible')
    network.dispatchEvent(new Event('online'))
    expect(resumed.mock.calls.length).toBe(3)
    vi.unstubAllGlobals()
  })
})

describe('the preview of a link cut while away', () => {
  afterEach(() => vi.unstubAllGlobals())

  async function left(away) {
    const page = Object.assign(new EventTarget(), { visibilityState: 'visible' })
    vi.stubGlobal('document', page)
    const api = createMockBackend(`?away=${away}`)
    const exits = []
    await api.terminalOpen('m1', 'drv_api_claude_1', 80, 24, { onData: () => {}, onExit: (exit) => exits.push(exit) })
    const see = (visibility) => {
      page.visibilityState = visibility
      page.dispatchEvent(new Event('visibilitychange'))
    }
    see('hidden')
    expect(exits).toEqual([])
    see('visible')
    return { api, exits }
  }

  it('says the link is lost on return', async () => {
    expect((await left('cut')).exits).toEqual([{ lost: true }])
  })

  it('never returns from the first reattachment when asked to hang, then does', async () => {
    const { api, exits } = await left('hang')
    expect(exits).toEqual([{ lost: true }])
    const handlers = { onData: () => {}, onExit: () => {} }
    const first = api.terminalOpen('m1', 'drv_api_claude_1', 80, 24, handlers)
    const second = api.terminalOpen('m1', 'drv_api_claude_1', 80, 24, handlers)
    expect(await Promise.race([first, second.then(() => 'second')])).toBe('second')
  })

  it('says nothing until the link is checked when it went silent', async () => {
    const { api, exits } = await left('mute')
    expect(exits).toEqual([])
    await api.machineCheck('m2')
    expect(exits).toEqual([])
    await api.machineCheck('m1')
    expect(exits).toEqual([{ lost: true }])
  })
})

describe('keys under the screen lock of a phone', () => {
  it('asks for the approval once at start-up and goes on when it is given', async () => {
    const { state, api, actions } = setup('?phone=lock&key=locked', memory())
    const unlocks = counted(api, 'keyUnlock')
    await actions.start()
    expect(unlocks).toHaveLength(1)
    expect(state.key.state).toBe('ready')
    expect(state.key.deviceLock).toBe(true)
    expect(state.machines.length).toBeGreaterThan(0)
  })

  it('stays locked, without an error, when the approval is refused', async () => {
    const { state, actions } = setup('?phone=lock&key=locked&approve=off', memory())
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
    await actions.start()
    logged.mockRestore()
    expect(state.key.state).toBe('locked')
    expect(state.startupError).toBeNull()
    expect(state.machines).toHaveLength(0)
  })

  it('never asks for an approval where a passphrase opens the key', async () => {
    const { state, api, actions } = setup('?key=locked&storage=passphrase', memory())
    const unlocks = counted(api, 'keyUnlock')
    await actions.start()
    expect(unlocks).toHaveLength(0)
    expect(state.key.state).toBe('locked')
  })

  it('names a picked file by a token and never by its content', async () => {
    const { api, actions } = setup('?phone=lock&pick=locked', memory())
    const picked = await actions.pickKey()
    expect(Object.keys(picked).sort()).toEqual(['algorithm', 'encrypted', 'fingerprint', 'name', 'path'])
    await expect(api.keyPreview({ path: picked.path, filePassphrase: '' })).rejects.toMatchObject({ code: 'key_file_locked' })
    await expect(actions.dropPickedKey()).resolves.toBeUndefined()
  })

  it('keeps a picked file until it is added or dropped, as the core does', async () => {
    const { state, api, actions } = setup('?phone=lock', memory())
    await actions.start()
    await actions.unlockKey('')
    const selection = { choice: IMPORT_KEY, path: (await actions.pickKey()).path, filePassphrase: '' }
    await actions.previewKey(selection)
    const save = (host) => actions.saveMachine({ machine: null, form: { label: 'atelier', host, port: 22, user: 'dev' }, hostKey: 'ssh-ed25519 AAAA', selection })

    await expect(save('refused.example.test')).rejects.toMatchObject({ code: 'auth_failed' })
    await save('atelier.example.test')
    expect(state.machines.some((machine) => machine.host === 'atelier.example.test')).toBe(true)
    await expect(api.keyPreview(selection)).rejects.toMatchObject({ code: 'key_file_unreadable' })

    const dropped = await actions.pickKey()
    await actions.dropPickedKey()
    await expect(api.keyPreview({ path: dropped.path, filePassphrase: '' })).rejects.toMatchObject({ code: 'key_file_unreadable' })
  })

  it('says that the code is needed when a biometric did not open the keys', async () => {
    const { api } = setup('?phone=lock&key=locked&approve=weak', memory())
    await expect(api.keyUnlock('')).rejects.toMatchObject({ code: 'key_needs_code' })
    expect(errorKey({ code: 'key_needs_code' })).toBe('errors.key_needs_code')
  })

  it('reports a key that could not move under the screen lock and keeps its passphrase', async () => {
    const { api } = setup('?phone=lock&key=locked&storage=passphrase&move=fail', memory())
    const opened = await api.keyUnlock('preview-passphrase')
    expect(opened).toMatchObject({ state: 'ready', moveFailed: true, needsPassphrase: true, deviceLock: false })
  })
})

describe('the order of the tabs of a session', () => {
  async function opened(search = '') {
    const { state, api, actions } = setup(search, memory())
    await actions.start()
    await actions.refreshSessions('m1')
    const names = () => state.sessions.m1.find((session) => session.name === 'api').tabs.map((tab) => tab.tmuxName)
    return { state, api, actions, names }
  }

  it('is shown at once and read back from the machine', async () => {
    const { actions, names } = await opened()
    const [first, second] = names()
    const saving = actions.orderTabs('m1', 'api', [second, first])
    expect(names()).toEqual([second, first])
    await saving
    expect(names()).toEqual([second, first])
  })

  it('comes back when the machine refuses it', async () => {
    const { api, actions, names } = await opened()
    const before = names()
    api.tabsOrder = async () => Promise.reject({ code: 'machine_busy' })
    await expect(actions.orderTabs('m1', 'api', [...before].reverse())).rejects.toMatchObject({ code: 'machine_busy' })
    expect(names()).toEqual(before)
  })

  it('writes two quick moves one after the other and keeps the last', async () => {
    const { api, actions, names } = await opened()
    const [first, second] = names()
    const writes = counted(api, 'tabsOrder')
    const forth = actions.orderTabs('m1', 'api', [second, first])
    const back = actions.orderTabs('m1', 'api', [first, second])
    await Promise.all([forth, back])
    expect(writes.map((call) => call[2])).toEqual([
      [second, first],
      [first, second]
    ])
    expect(names()).toEqual([first, second])
  })

  it('holds while a list read before the write comes in', async () => {
    const { api, actions, names } = await opened()
    const [first, second] = names()
    let release
    const held = api.tabsOrder
    api.tabsOrder = async (...args) => {
      await new Promise((resolve) => {
        release = resolve
      })
      return held(...args)
    }
    const saving = actions.orderTabs('m1', 'api', [second, first])
    await actions.refreshSessions('m1')
    expect(names()).toEqual([second, first])
    release()
    await saving
    expect(names()).toEqual([second, first])
  })
})

describe('a status report seen in a terminal', () => {
  it('reads the sessions of that machine at once, then at most once a second', async () => {
    vi.useFakeTimers()
    let time = 10000
    const state = reactive({ ...fleet, machines: [{ id: 'm1' }], sessions: {}, windows: {}, status: { m1: { state: 'ok' } } })
    const sessionsList = vi.fn(async () => ({ sessions: [] }))
    const actions = createFleetActions({ sessionsList }, state, memory(), () => time)
    const listed = () => sessionsList.mock.calls.length
    const pass = async (ms) => {
      time += ms
      await vi.advanceTimersByTimeAsync(ms)
    }
    actions.stateReported('m1')
    actions.stateReported('m1')
    await pass(0)
    const first = listed()
    actions.stateReported('m1')
    actions.stateReported('m1')
    await pass(999)
    expect(listed()).toBe(first)
    await pass(1)
    expect(listed()).toBe(first + 1)
    await pass(5000)
    expect([first, listed(), vi.getTimerCount()]).toEqual([1, 2, 0])
    actions.stateReported('gone')
    await pass(0)
    expect(listed()).toBe(2)
    vi.stubGlobal('document', { visibilityState: 'hidden' })
    actions.stateReported('m1')
    await pass(1000)
    vi.unstubAllGlobals()
    state.status.m1 = { state: 'error', error: { code: 'auth_failed' } }
    actions.stateReported('m1')
    await pass(1000)
    expect(listed()).toBe(2)
    vi.useRealTimers()
  })
})
