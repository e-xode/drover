import { reactive } from 'vue'
import { backend } from '../backend'
import { normalizeError } from '../shared/errors'
import { IMPORT_KEY } from '../shared/keys'
import { selectionKey } from '../shared/names'
import { DEFAULT_SETTINGS } from '../shared/settings'

const POLL_INTERVAL_MS = 5000
const DEFAULT_COLS = 120
const DEFAULT_ROWS = 32

export const fleet = reactive({
  ready: false,
  startupError: null,
  settings: DEFAULT_SETTINGS,
  key: { state: 'missing', publicKey: null, needsPassphrase: false, storage: '', installCommand: null, canImport: false },
  machines: [],
  sessions: {},
  status: {},
  selection: null,
  activeTab: {}
})

let pollTimer = null

export function createFleetActions(api = backend, state = fleet) {
  async function refreshSessions(machineId) {
    if (!state.status[machineId] || state.status[machineId].state === 'idle') {
      state.status[machineId] = { state: 'loading', error: null }
    }
    try {
      state.sessions[machineId] = await api.sessionsList(machineId)
      state.status[machineId] = { state: 'ok', error: null }
    } catch (error) {
      state.status[machineId] = { state: 'error', error: normalizeError(error) }
    }
    reconcileSelection()
  }

  function reconcileSelection() {
    if (!state.selection) {
      return
    }
    const { machineId, session } = state.selection
    const machineKnown = state.machines.some((machine) => machine.id === machineId)
    const status = state.status[machineId]
    const listed = (state.sessions[machineId] || []).find((item) => item.name === session)
    if (!machineKnown || (status?.state === 'ok' && !listed)) {
      state.selection = null
      return
    }
    if (listed) {
      const key = selectionKey(machineId, session)
      if (!listed.tabs.some((tab) => tab.tmuxName === state.activeTab[key])) {
        state.activeTab[key] = listed.tabs[0]?.tmuxName
      }
    }
  }

  async function loadMachines() {
    state.machines = await api.machinesList()
    await Promise.all(state.machines.map((machine) => refreshSessions(machine.id)))
  }

  async function start() {
    state.startupError = null
    try {
      state.settings = await api.settingsGet()
      state.key = await api.keyStatus()
      if (state.key.state === 'ready') {
        await loadMachines()
      }
    } catch (error) {
      state.startupError = normalizeError(error)
    }
    state.ready = true
  }

  async function reloadMachines() {
    try {
      await loadMachines()
    } catch (error) {
      console.error(error)
      state.startupError = normalizeError(error)
    }
  }

  async function createKey(passphrase) {
    state.key = await api.keyCreate(passphrase)
    await reloadMachines()
  }

  async function unlockKey(passphrase) {
    state.key = await api.keyUnlock(passphrase)
    await reloadMachines()
  }

  async function importKey(request) {
    state.key = await api.keyImport(request)
    state.status = {}
    await reloadMachines()
  }

  async function addMachine(form, hostKey) {
    const machine = await api.machineAdd({ ...form, hostKey })
    state.machines.push(machine)
    await refreshSessions(machine.id)
    return machine
  }

  async function removeMachine(machineId) {
    await api.machineRemove(machineId)
    state.machines = state.machines.filter((machine) => machine.id !== machineId)
    delete state.sessions[machineId]
    delete state.status[machineId]
    reconcileSelection()
  }

  async function trustHostKey(machineId, hostKey) {
    const updated = await api.machineTrustHostKey(machineId, hostKey)
    state.machines = state.machines.map((machine) => (machine.id === machineId ? updated : machine))
    await refreshSessions(machineId)
  }

  async function resolveKey({ choice, path, filePassphrase }) {
    if (choice === IMPORT_KEY) {
      return api.keyAdd({ path, filePassphrase })
    }
    if (!choice) {
      return { name: '', installCommand: state.key.installCommand || '' }
    }
    const found = (await api.keyList()).find((key) => key.name === choice)
    if (!found) {
      throw { code: 'key_unknown' }
    }
    return found
  }

  async function setMachineKey(machineId, key) {
    const updated = await api.machineSetKey(machineId, key)
    state.machines = state.machines.map((machine) => (machine.id === machineId ? updated : machine))
    await refreshSessions(machineId)
  }

  function select(machineId, session) {
    state.selection = { machineId, session }
    reconcileSelection()
  }

  function selectTab(machineId, session, tmuxName) {
    state.activeTab[selectionKey(machineId, session)] = tmuxName
  }

  async function addTab(machineId, session, kind, directory) {
    const tab = await api.tabCreate(machineId, session, kind, directory, DEFAULT_COLS, DEFAULT_ROWS)
    await refreshSessions(machineId)
    select(machineId, session)
    selectTab(machineId, session, tab.tmuxName)
    return tab
  }

  async function killTab(machineId, tmuxName) {
    await api.tabKill(machineId, tmuxName)
    await refreshSessions(machineId)
  }

  function pollOnce() {
    return Promise.all(
      state.machines
        .filter((machine) => state.status[machine.id]?.state === 'ok')
        .map((machine) => refreshSessions(machine.id))
    )
  }

  return {
    start,
    createKey,
    unlockKey,
    importKey,
    listKeyCandidates: () => api.keyCandidates(),
    listKeys: () => api.keyList(),
    resolveKey,
    setMachineKey,
    addMachine,
    removeMachine,
    trustHostKey,
    refreshSessions,
    select,
    selectTab,
    addTab,
    killTab,
    pollOnce,
    probeMachine: (host, port) => api.machineProbe(host, port)
  }
}

export const actions = createFleetActions()

export function startPolling() {
  stopPolling()
  pollTimer = setInterval(() => {
    if (globalThis.document?.visibilityState !== 'hidden') {
      actions.pollOnce()
    }
  }, POLL_INTERVAL_MS)
}

export function stopPolling() {
  if (pollTimer) {
    clearInterval(pollTimer)
    pollTimer = null
  }
}

export function selectedSession() {
  if (!fleet.selection) {
    return null
  }
  const { machineId, session } = fleet.selection
  const machine = fleet.machines.find((item) => item.id === machineId)
  const found = (fleet.sessions[machineId] || []).find((item) => item.name === session)
  if (!machine || !found) {
    return null
  }
  return { machine, session: found, activeTab: fleet.activeTab[selectionKey(machineId, session)] }
}
