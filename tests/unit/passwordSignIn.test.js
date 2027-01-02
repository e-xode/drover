import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { reactive } from 'vue'
import { createMockBackend } from '../../src/backend/mock'
import { readHidden } from '../../src/shared/hidden'
import { veilOf } from '../../src/shared/link'
import { PASSWORD, asksForPassword, keySource, newKeySelection, signInChoice, signInOf, wantsNewPassword } from '../../src/shared/keys'
import { DEFAULT_NOTICES } from '../../src/shared/notices'
import { createFleetActions } from '../../src/stores/fleet'

const FORM = { label: 'Workshop', host: 'workshop.example.test', port: 22, user: 'dev' }

function typed(password) {
  return { ...newKeySelection(PASSWORD), password }
}

function setup(search = '') {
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
    hidden: readHidden(),
    peeked: [],
    quiet: [],
    noticeSettings: DEFAULT_NOTICES,
    dictationLanguage: 'auto',
    notices: [],
    resumes: 0,
    leftAt: 0
  })
  const api = createMockBackend(search)
  return { state, api, actions: createFleetActions(api, state) }
}

async function settled(work) {
  const outcome = work.then(
    (value) => ({ value }),
    (error) => ({ error })
  )
  await vi.runAllTimersAsync()
  const { value, error } = await outcome
  if (error) {
    throw error
  }
  return value
}

function add(actions, password, host = FORM.host) {
  return settled(actions.saveMachine({ form: { ...FORM, host }, hostKey: 'ssh-ed25519 AAAA', selection: typed(password) }))
}

describe('signing in with a password', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    vi.spyOn(console, 'error').mockImplementation(() => {})
  })

  afterEach(() => {
    vi.useRealTimers()
    vi.restoreAllMocks()
  })

  it('tells the core how a machine signs in, and sends no key with a password', () => {
    expect(signInOf(typed('open'))).toEqual({ signIn: 'password', password: 'open' })
    expect(signInOf(typed(''))).toEqual({ signIn: 'password' })
    expect(signInOf({ ...newKeySelection('id_work'), password: 'open' })).toEqual({ signIn: 'key' })
    expect(keySource(typed('open'))).toEqual({ key: '', file: null })
    expect(signInChoice({ signIn: 'password', key: '' })).toBe(PASSWORD)
    expect(signInChoice({ signIn: 'key', key: 'id_work' })).toBe('id_work')
    expect(signInChoice(null)).toBe('')
  })

  it('adds a machine without ever handing the password back', async () => {
    const { state, api, actions } = setup('?key=missing')
    const machine = await add(actions, 'open sesame')
    expect(machine).toMatchObject({ signIn: 'password', key: '' })
    expect(state.status[machine.id].state).toBe('ok')
    expect(JSON.stringify([await api.machinesList(), state.machines])).not.toContain('open sesame')
  })

  it.each([
    ['refused.example.test', 'password_refused'],
    ['code.example.test', 'password_second_step'],
    ['keyonly.example.test', 'password_unavailable'],
    ['expired.example.test', 'password_expired']
  ])('keeps nothing of %s, which answers %s', async (host, code) => {
    const { state, actions } = setup()
    await expect(add(actions, 'open', host)).rejects.toMatchObject({ code })
    expect(state.machines).toHaveLength(0)
  })

  it('uses the stored password only for the machine it was typed for', async () => {
    const { state, actions } = setup('?empty')
    const machine = await add(actions, 'open')
    const renamed = { ...FORM, label: 'Bench' }
    await settled(actions.saveMachine({ machine, form: renamed, selection: typed('') }))
    const [saved] = state.machines
    expect(saved.label).toBe('Bench')
    await expect(settled(actions.saveMachine({ machine: saved, form: { ...renamed, user: 'other' }, selection: typed('') }))).rejects.toMatchObject({
      code: 'password_needed'
    })
  })

  it('takes up a move that was saved although the update failed', async () => {
    const { state, api, actions } = setup('?empty')
    const machine = await add(actions, 'open')
    const applied = api.machineUpdate
    api.machineUpdate = async (...change) => {
      await applied(...change)
      throw { code: 'password_store' }
    }
    const form = { ...FORM, host: 'bench.example.test' }
    const saving = actions.saveMachine({ machine, form, hostKey: 'ssh-ed25519 AAAA', selection: typed('open') })
    await expect(settled(saving)).rejects.toMatchObject({ code: 'password_store' })
    expect(state.machines[0].host).toBe('bench.example.test')
  })

  it('asks at each opening where the device cannot keep it', async () => {
    const { state, api, actions } = setup('?password&passwords=memory')
    expect((await api.keyStatus()).keepsPasswords).toBe(false)
    await settled(actions.start())
    expect(state.status.m13.error.code).toBe('password_needed')
    const machine = state.machines.find((item) => item.id === 'm13')
    await settled(actions.saveMachine({ machine, form: { label: machine.label, host: machine.host, port: 22, user: machine.user }, selection: typed('open') }))
    expect(state.status.m13.state).toBe('ok')
  })

  it('stops at a refusal until the password is typed again', async () => {
    const { state, api, actions } = setup('?password=refused')
    await settled(actions.start())
    expect(state.status.m13.state).toBe('ok')
    let lost = false
    await api.terminalOpen('m13', 'drv_project-api_claude_1', 80, 24, { onData() {}, onExit: () => (lost = true) })
    await vi.runAllTimersAsync()
    expect(lost).toBe(true)
    await settled(actions.refreshSessions('m13'))
    expect(state.status.m13.error.code).toBe('password_refused')
    await settled(actions.reconnect('m13'))
    expect(state.status.m13.error.code).toBe('password_refused')
    const machine = state.machines.find((item) => item.id === 'm13')
    await settled(actions.saveMachine({ machine, form: { label: machine.label, host: machine.host, port: 22, user: machine.user }, selection: typed('new one') }))
    expect(state.status.m13.state).toBe('ok')
  })

  it('offers to type it in place of another try, on a refusal and when none is kept', () => {
    expect(['password_needed', 'password_refused', 'password_expired', 'password_store'].map(asksForPassword)).toEqual([true, true, false, false])
    expect(['password_expired', 'password_second_step', 'password_unavailable'].map(wantsNewPassword)).toEqual([true, false, false])
    const refused = { state: 'error', error: { code: 'password_refused' } }
    expect(veilOf('failed', 'link_lost', refused)).toMatchObject({ message: 'errors.password_refused', calm: false, password: true })
    expect(veilOf('lost', 'link_lost', refused)).toMatchObject({ calm: false, password: true })
  })
})
