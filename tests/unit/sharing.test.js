import { readFileSync } from 'node:fs'
import { effectScope, nextTick, reactive, ref } from 'vue'
import { describe, expect, it, vi } from 'vitest'
import { createMockBackend } from '../../src/backend/mock'
import en from '../../src/i18n/en.json'
import fr from '../../src/i18n/fr.json'
import { sharedOnto } from '../../src/shared/sharing'
import { useDragSlot } from '../../src/shared/useDragSlot'
import { useFollowedName } from '../../src/shared/useFollowedName'
import { createFleetActions } from '../../src/stores/fleet'

function memory() {
  const values = new Map()
  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value),
    removeItem: (key) => values.delete(key)
  }
}

function setup(api = createMockBackend(''), storage = memory()) {
  const state = reactive({
    key: { state: 'ready' },
    machines: [],
    sessions: {},
    status: {},
    engine: {},
    windows: {},
    selection: null,
    activeTab: {},
    seen: {},
    hidden: [],
    peeked: [],
    quiet: [],
    noticeSettings: {},
    notices: []
  })
  return { state, api, actions: createFleetActions(api, state, storage) }
}

const labels = (state) => state.machines.map((machine) => machine.label)

function renamedElsewhere(api, names) {
  const list = api.sessionsList
  const machines = api.machinesList
  let moved = false
  api.sessionsList = async (machineId) => {
    const answer = await list(machineId)
    if (machineId !== 'm1' || moved) {
      return answer
    }
    moved = true
    return { ...answer, machinesChanged: true }
  }
  api.machinesList = async () => {
    const column = await machines()
    return moved ? names.map(([id, label]) => ({ ...column.find((machine) => machine.id === id), label })) : column
  }
}

describe('the names and order shared between devices', () => {
  it('takes the labels and the order of the core without dropping or adding a machine', () => {
    const shown = [
      { id: 'a', label: 'A', host: 'a.example.test' },
      { id: 'b', label: 'B', host: 'b.example.test' }
    ]
    const taken = sharedOnto(shown, [
      { id: 'b', label: 'Bee' },
      { id: 'a', label: 'A' },
      { id: 'gone', label: 'Gone' }
    ])
    expect(taken.map(({ id, label, host }) => [id, label, host])).toEqual([
      ['b', 'Bee', 'b.example.test'],
      ['a', 'A', 'a.example.test']
    ])
  })

  it('keeps an untouched name field on the name another device gave, and a typed one as typed', async () => {
    const scope = effectScope()
    const name = ref('Dev')
    const form = reactive({ label: 'Dev' })
    scope.run(() => useFollowedName(form, () => name.value))
    name.value = 'Forge'
    await nextTick()
    expect(form.label).toBe('Forge')
    form.label = 'Mine'
    name.value = 'Anvil'
    await nextTick()
    expect(form.label).toBe('Mine')
    scope.stop()
  })

  it('names this computer as the core does before it has a name of its own', () => {
    const core = readFileSync('crates/drover-core/src/shared.rs', 'utf8')
    const unset = core.match(/UNSET_LOCAL_LABELS: \[&str; 2\] = \["([^"]+)", "([^"]+)"\]/)
    expect(unset?.slice(1)).toEqual([en.machines.thisComputer, fr.machines.thisComputer])
  })

  it('shows what another device renamed as soon as a listing says so', async () => {
    const api = createMockBackend('')
    renamedElsewhere(api, [
      ['m2', 'Staging'],
      ['m1', 'Forge'],
      ['m3', 'Laptop']
    ])
    const { state, actions } = setup(api)
    state.machines = await api.machinesList()
    await actions.refreshSessions('m1')
    expect(labels(state)).toEqual(['Staging', 'Forge', 'Laptop'])
  })

  it('waits for the end of a drag or of a rename before moving anything', async () => {
    const api = createMockBackend('')
    renamedElsewhere(api, [
      ['m2', 'Staging'],
      ['m1', 'Forge'],
      ['m3', 'Laptop']
    ])
    const { state, actions } = setup(api)
    state.machines = await api.machinesList()
    const before = labels(state)
    await actions.holdMachines('drag', true)
    await actions.holdMachines('rename', true)
    await actions.refreshSessions('m1')
    expect(labels(state)).toEqual(before)
    await actions.holdMachines('drag', false)
    expect(labels(state)).toEqual(before)
    await actions.holdMachines('rename', false)
    expect(labels(state)).toEqual(['Staging', 'Forge', 'Laptop'])
  })

  it('writes a sharing failure to the console and shows nothing', async () => {
    const api = createMockBackend('')
    const list = api.sessionsList
    const failure = { code: 'io', message: 'shared.json' }
    api.sessionsList = async (machineId) => ({ ...(await list(machineId)), sharingFailure: failure })
    const { state, actions } = setup(api)
    const reported = vi.spyOn(console, 'error').mockImplementation(() => {})
    state.machines = await api.machinesList()
    await actions.refreshSessions('m1')
    expect(reported).toHaveBeenCalledWith(failure)
    expect(state.status.m1.state).toBe('ok')
    expect(state.status.m1.error).toBeNull()
    expect(state.notices).toEqual([])
    reported.mockRestore()
  })
})

describe('a lifted machine', () => {
  function element(box, closest) {
    return {
      dataset: {},
      style: {},
      getBoundingClientRect: () => box,
      closest: closest ?? (() => null),
      addEventListener: () => {},
      removeEventListener: () => {},
      setPointerCapture: () => {}
    }
  }

  it('says when it is held and when it is let go', () => {
    const listeners = {}
    vi.stubGlobal('window', { addEventListener: (type, listener) => (listeners[type] = listener), removeEventListener: () => {} })
    vi.stubGlobal('document', { activeElement: null })
    vi.stubGlobal('requestAnimationFrame', () => 1)
    vi.stubGlobal('cancelAnimationFrame', () => {})
    vi.stubGlobal('matchMedia', () => ({ matches: true }))
    const warned = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const box = (top) => ({ top, height: 20 })
    const slot = element(box(0))
    const items = [element(box(0)), element(box(20))]
    const container = element(box(0))
    container.querySelectorAll = () => items
    container.querySelector = () => slot
    items.forEach((item, index) => {
      item.parentElement = container
      item.dataset.dragId = `m${index + 1}`
    })
    const area = { ...element({ top: 0, bottom: 100, height: 100 }), scrollTop: 0, scrollHeight: 100, clientHeight: 100 }
    const held = vi.fn()
    const dropped = vi.fn()
    const drag = useDragSlot({ scroller: { value: area }, axis: 'y', ids: () => '', onDrop: dropped, onHold: held })
    const pointer = (clientY) => ({ pointerId: 1, isPrimary: true, button: 0, pointerType: 'mouse', clientX: 0, clientY })
    drag.start({ ...pointer(5), target: { closest: () => null }, currentTarget: { closest: () => items[0] } })
    expect(held).not.toHaveBeenCalled()
    listeners.pointermove(pointer(35))
    expect(held.mock.calls).toEqual([[true]])
    listeners.pointerup(pointer(35))
    expect(held.mock.calls).toEqual([[true], [false]])
    expect(dropped).toHaveBeenCalledWith(['m2', 'm1'], container, 'm1')
    warned.mockRestore()
    vi.unstubAllGlobals()
  })
})

describe('the update of a Windows engine that cannot share', () => {
  async function listed() {
    const built = setup(createMockBackend('windows&unshared'))
    await built.actions.start()
    return built
  }

  it('is offered for that machine only and leaves its sessions as they are', async () => {
    const { state } = await listed()
    expect(state.status.m5).toMatchObject({ state: 'ok', outdated: false, lacksNames: true, needs: null })
    expect(state.status.m1.lacksNames).toBeUndefined()
  })

  it('is no longer offered once the click has installed it', async () => {
    const { state, api, actions } = await listed()
    const installed = vi.spyOn(api, 'engineInstall')
    await actions.installEngine('m5')
    expect(installed).toHaveBeenCalledWith('m5')
    expect(state.status.m5.lacksNames).toBeUndefined()
    expect(state.engine.m5).toBeUndefined()
  })

  it('keeps the error of a failed update through a listing', async () => {
    const { state, api, actions } = await listed()
    api.engineInstall = () => Promise.reject({ code: 'engine_install_failed', message: 'refused' })
    await actions.installEngine('m5')
    await actions.refreshSessions('m5')
    expect(state.engine.m5).toMatchObject({ installing: false, error: { code: 'engine_install_failed' } })
    expect(state.status.m5.lacksNames).toBe(true)
  })

  it('does not list the machine on its own while the engine is being replaced', async () => {
    const { api, actions } = await listed()
    let replaced
    api.engineInstall = () => new Promise((resolve) => (replaced = resolve))
    const listings = vi.spyOn(api, 'sessionsList')
    const asked = () => listings.mock.calls.map(([machineId]) => machineId)
    const updating = actions.installEngine('m5')
    await actions.pollOnce()
    await actions.resumed()
    expect(asked()).toContain('m1')
    expect(asked()).not.toContain('m5')
    replaced()
    await updating
    expect(asked()).toContain('m5')
  })

  it('does not list it either while the hooks replace the engine', async () => {
    const { api, actions } = await listed()
    let replaced
    api.engineUpdate = () => new Promise((resolve) => (replaced = resolve))
    const listings = vi.spyOn(api, 'sessionsList')
    const asked = () => listings.mock.calls.map(([machineId]) => machineId)
    const updating = actions.updateEngineForHooks('m5')
    await actions.pollOnce()
    await actions.resumed()
    expect(asked()).toContain('m1')
    expect(asked()).not.toContain('m5')
    replaced()
    await updating
    expect(asked()).toContain('m5')
  })

  it('lists it again after a replacement by the hooks that failed', async () => {
    const { api, actions } = await listed()
    api.engineUpdate = () => Promise.reject({ code: 'engine_install_failed', message: 'refused' })
    const listings = vi.spyOn(api, 'sessionsList')
    await expect(actions.updateEngineForHooks('m5')).rejects.toMatchObject({ code: 'engine_install_failed' })
    await actions.pollOnce()
    expect(listings.mock.calls.map(([machineId]) => machineId)).toContain('m5')
  })
})
