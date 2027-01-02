import { readFileSync } from 'node:fs'
import { createSSRApp, effectScope, nextTick, reactive, ref } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { describe, expect, it, vi } from 'vitest'
import HostKeyDialog from '../../src/components/HostKeyDialog.vue'
import SideBar from '../../src/components/SideBar.vue'
import { createMockBackend } from '../../src/backend/mock'
import en from '../../src/i18n/en.json'
import fr from '../../src/i18n/fr.json'
import { i18n } from '../../src/i18n'
import { addressOf, asksToShare, sharedOnto } from '../../src/shared/sharing'
import { useDragSlot } from '../../src/shared/useDragSlot'
import { useFollowedName } from '../../src/shared/useFollowedName'
import { createFleetActions, fleet } from '../../src/stores/fleet'

function memory() {
  const values = new Map()
  return {
    getItem: (key) => values.get(key) ?? null,
    setItem: (key, value) => values.set(key, value),
    removeItem: (key) => values.delete(key)
  }
}

function setup(search = '', storage = memory(), api = createMockBackend(search)) {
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
  return { state, api, storage, actions: createFleetActions(api, state, storage) }
}

async function listed(search) {
  const context = setup(search)
  context.state.machines = await context.api.machinesList()
  await Promise.all(context.state.machines.map((machine) => context.actions.refreshSessions(machine.id)))
  return context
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

  it('says which address a machine has', () => {
    expect(addressOf({ user: 'dev', host: 'dev.example.test', port: 2222 })).toBe('dev@dev.example.test:2222')
    expect(addressOf({ user: 'dev', host: '2001:db8::1', port: 22 })).toBe('dev@[2001:db8::1]:22')
  })

  it('shows the address in the window that asks to check a host key', async () => {
    const machine = { id: 'm1', label: 'Dev', host: '2001:db8::1', port: 2222, user: 'dev', hostKeyFingerprint: '' }
    const context = {}
    const html = await renderToString(createSSRApp(HostKeyDialog, { machine }).use(i18n), context)
    expect(html + Object.values(context.teleports ?? {}).join('')).toContain('dev@[2001:db8::1]:2222')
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
    const { state, actions } = setup('', memory(), api)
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
    const { state, actions } = setup('', memory(), api)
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

  it('asks to share once every machine has answered, until shared or closed', async () => {
    const { state, actions, api } = setup('share')
    state.machines = await api.machinesList()
    await actions.refreshSessions('m1')
    expect(asksToShare(state)).toBe(false)
    await Promise.all(state.machines.map((machine) => actions.refreshSessions(machine.id)))
    expect(asksToShare(state)).toBe(true)
    await actions.shareMachines()
    expect(asksToShare(state)).toBe(false)
    await actions.refreshSessions('m1')
    expect(asksToShare(state)).toBe(false)
  })

  it('does not ask to share where no machine is reached over a connection', async () => {
    const { state } = await listed('share')
    state.machines = [{ id: 'm1', label: 'This computer', local: true }]
    expect(asksToShare(state)).toBe(false)
  })

  it('does not ask to share where the only other machines are Windows ones', async () => {
    const { state } = await listed('share&windows')
    const windows = state.machines.find((machine) => machine.id === 'm5')
    state.machines = [{ id: 'm1', label: 'This computer', local: true }, windows]
    expect(state.status.m5.unshared).toBe(true)
    expect(asksToShare(state)).toBe(false)
    state.machines = [...state.machines, { id: 'm2', label: 'Forge' }]
    expect(asksToShare(state)).toBe(true)
  })

  it('says that sharing failed and still offers it', async () => {
    const context = await listed('share=fail')
    await expect(context.actions.shareMachines()).rejects.toMatchObject({ code: 'unreachable' })
    expect(asksToShare(context.state)).toBe(true)
  })

  it('keeps the line about a rename while the machine is in error or slow', async () => {
    for (const code of ['host_key_changed', 'unreachable', 'machine_busy']) {
      const { state, actions, api } = await listed('renamed')
      api.sessionsList = () => Promise.reject({ code, message: code })
      await actions.refreshSessions('m1')
      expect(state.status.m1.state).not.toBe('ok')
      expect(state.status.m1.renamedFrom).toBe('Old server')
    }
  })

  it('keeps the card closed on the device once closed', async () => {
    const context = await listed('share')
    expect(asksToShare(context.state)).toBe(true)
    context.actions.dismissShare()
    expect(asksToShare(context.state)).toBe(false)
    expect(context.storage.getItem('drover.shareDismissed')).toBe('true')
  })

  it('keeps the line about a machine renamed elsewhere until it is closed', async () => {
    const { state, actions, api } = await listed('renamed')
    const seen = vi.spyOn(api, 'machineRenameSeen')
    expect(state.status.m1.renamedFrom).toBe('Old server')
    await actions.closeRenamed('m1')
    expect(seen).toHaveBeenCalledWith('m1')
    await actions.refreshSessions('m1')
    expect(state.status.m1.renamedFrom).toBeUndefined()
  })

  it('says that a Windows machine over SSH is not shared', async () => {
    const { state } = await listed('windows')
    expect(state.status.m5.unshared).toBe(true)
    expect(state.status.m1.unshared).toBeUndefined()
  })

  it('draws the line with the address the machine is reached at', async () => {
    fleet.machines = await createMockBackend('').machinesList()
    fleet.status.m1 = { state: 'ok', error: null, renamedFrom: 'Old server' }
    const html = await renderToString(createSSRApp(SideBar).use(i18n))
    expect(html.match(/machine__renamed-text/g)).toHaveLength(1)
    expect(html).toContain('Old server')
    expect(html).toContain('dev@dev.example.test')
    fleet.collapsed = ['m1']
    expect(await renderToString(createSSRApp(SideBar).use(i18n))).not.toContain('machine__renamed')
    fleet.collapsed = []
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
