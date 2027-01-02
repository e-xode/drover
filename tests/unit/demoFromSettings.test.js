import { createSSRApp } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const ANDROID = 'Mozilla/5.0 (Linux; Android 14; wv)'
const MACHINES = [
  { id: 'm1', label: 'Atelier', host: 'atelier.example.test', port: 22, user: 'dev', local: false },
  { id: 'm2', label: 'Grange', host: 'grange.example.test', port: 22, user: 'dev', local: false }
]
const KEY = { state: 'ready', publicKey: 'ssh-ed25519 AAAA', needsPassphrase: false, storage: 'keyring', deviceLock: true, movesToDeviceLock: false, moveFailed: false }
const HANDLERS = { onData: () => {}, onExit: () => {} }

function storage() {
  const kept = new Map()
  return {
    kept,
    getItem: (key) => kept.get(key) ?? null,
    setItem: (key, value) => kept.set(key, String(value)),
    removeItem: (key) => kept.delete(key)
  }
}

async function core() {
  const { DEFAULT_SETTINGS } = await import('../../src/shared/settings')
  const { shippedAppearance } = await import('../../src/shared/theme')
  const { DEFAULT_THEME } = await import('../../src/shared/themes')
  const asked = []
  let terminals = 0
  const hidden = new Set()
  const answers = {
    settings_get: () => ({ ...DEFAULT_SETTINGS, language: 'fr' }),
    theme_get: () => shippedAppearance(DEFAULT_THEME),
    key_status: () => KEY,
    speech_get: () => ({ voice: 'off', choices: ['off', 'device', 'server'], address: '', model: '', name: '', hasKey: false, refused: false }),
    voice_get: () => ({ transcriber: 'device', choices: ['off', 'device', 'server'], address: '', hasKey: false, refused: false }),
    machines_list: () => MACHINES,
    sessions_list: ({ machineId }) => ({ sessions: [{ name: 'api', label: 'api', hidden: hidden.has(machineId), tabs: [{ tmuxName: 'drv_api_claude_1', kind: 'claude', index: 1, state: null }] }] }),
    session_hide: ({ machineId }) => {
      hidden.add(machineId)
    },
    terminal_open: () => (terminals += 1)
  }
  return {
    asked,
    answers,
    commands: () => asked.map(([command]) => command).filter((command) => !command.startsWith('plugin:')),
    invoke: async (command, args) => {
      asked.push([command, args])
      return answers[command]?.(args)
    }
  }
}

async function page() {
  vi.resetModules()
  const { backend, openBackend } = await import('../../src/backend')
  await openBackend()
  const { actions, fleet } = await import('../../src/stores/fleet')
  const demo = await import('../../src/shared/demo')
  await actions.start()
  return { backend, actions, fleet, ...demo }
}

function held(fleet) {
  return JSON.parse(
    JSON.stringify({
      machines: fleet.machines,
      settings: fleet.settings,
      key: fleet.key,
      collapsed: fleet.collapsed,
      hidden: fleet.hidden,
      quiet: fleet.quiet,
      noticeSettings: fleet.noticeSettings,
      dictationLanguage: fleet.dictationLanguage,
      sessions: fleet.sessions
    })
  )
}

let machine
let local
let reload

beforeEach(async () => {
  vi.resetModules()
  machine = await core()
  local = storage()
  reload = vi.fn()
  vi.stubGlobal('window', globalThis)
  vi.stubGlobal('navigator', { language: 'fr-FR', userAgent: ANDROID })
  vi.stubGlobal('localStorage', local)
  vi.stubGlobal('sessionStorage', storage())
  vi.stubGlobal('location', { reload, search: '' })
  vi.stubGlobal('__TAURI_INTERNALS__', { invoke: machine.invoke, transformCallback: () => 1 })
})

afterEach(() => vi.unstubAllGlobals())

describe('the demonstration opened with machines added', () => {
  it('only detaches the terminals, leaves everything as it was, and gives it back', async () => {
    const first = await page()
    first.actions.fold('m2', true)
    await first.actions.hide('m1', 'api')
    first.actions.setQuiet('m1', true)
    first.actions.setNotices({ shown: false })
    first.actions.setDictationLanguage('en')
    await first.backend.terminalOpen('m1', 'drv_api_claude_1', 80, 24, HANDLERS)
    await first.backend.terminalOpen('m2', 'drv_api_claude_1', 80, 24, HANDLERS)
    const before = held(first.fleet)
    const kept = [...local.kept]
    machine.asked.length = 0

    expect(await first.enterDemo(first.backend, first.fleet.settings)).toBe(true)
    expect(machine.commands()).toEqual(['voice_get', 'dictation_cancel', 'terminal_close', 'terminal_close'])
    expect(machine.asked.filter(([command]) => command === 'terminal_close').map(([, args]) => args.id)).toEqual([1, 2])
    expect(reload).toHaveBeenCalledTimes(1)

    machine.asked.length = 0
    const invented = await page()
    expect(invented.fleet.machines.map((item) => item.host)).toEqual(['dev', 'staging', 'build', 'windows-office', 'laptop'].map((name) => `${name}.example.test`))
    expect(invented.fleet.settings.language).toBe('fr')
    invented.actions.fold('m1', true)
    invented.actions.setQuiet('m2', true)
    await invented.actions.pollOnce()
    await invented.actions.resumed()
    expect(machine.commands()).toEqual(['voice_get'])
    expect([...local.kept]).toEqual(kept)

    machine.asked.length = 0
    await invented.quitDemo(invented.backend)
    expect(machine.commands()).toEqual(['dictation_cancel'])
    expect(reload).toHaveBeenCalledTimes(2)

    machine.asked.length = 0
    const back = await page()
    expect(held(back.fleet)).toEqual(before)
    expect(machine.commands()).not.toContain('key_unlock')
    expect(machine.commands().filter((command) => /kill|delete|remove|create/.test(command))).toEqual([])
  })

  it('closes a terminal that was still opening, and opens no other one', async () => {
    const first = await page()
    let arrive = null
    machine.answers.terminal_open = () => new Promise((resolve) => (arrive = resolve))
    first.backend.terminalOpen('m1', 'drv_api_claude_1', 80, 24, HANDLERS)
    await vi.waitFor(() => expect(arrive).not.toBeNull())
    machine.asked.length = 0
    const closing = vi.spyOn(first.backend, 'closeTerminals')
    const left = first.enterDemo(first.backend, first.fleet.settings)
    await vi.waitFor(() => expect(closing).toHaveBeenCalled())
    first.backend.terminalOpen('m2', 'drv_api_claude_1', 80, 24, HANDLERS)
    arrive(7)
    await left
    expect(machine.commands()).toEqual(['voice_get', 'dictation_cancel', 'terminal_close'])
    expect(machine.asked.at(-1)[1]).toEqual({ id: 7 })
  })

  it('closes the open terminals even when an opening never answers', async () => {
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
    const first = await page()
    await first.backend.terminalOpen('m1', 'drv_api_claude_1', 80, 24, HANDLERS)
    machine.answers.terminal_open = () => new Promise(() => {})
    first.backend.terminalOpen('m2', 'drv_api_claude_1', 80, 24, HANDLERS)
    await vi.waitFor(() => expect(machine.commands().filter((command) => command === 'terminal_open')).toHaveLength(2))
    machine.asked.length = 0
    vi.useFakeTimers()
    const left = first.enterDemo(first.backend, first.fleet.settings)
    await vi.advanceTimersByTimeAsync(100)
    expect(machine.commands()).toEqual(['voice_get', 'dictation_cancel', 'terminal_close'])
    expect(machine.asked.at(-1)[1]).toEqual({ id: 1 })
    expect(reload).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(3000)
    expect(await left).toBe(true)
    expect(reload).toHaveBeenCalledTimes(1)
    vi.useRealTimers()
    logged.mockRestore()
  })

  it('closes a late terminal as soon as it answers, whatever another one does', async () => {
    const first = await page()
    const answers = []
    machine.answers.terminal_open = () => new Promise((resolve) => answers.push(resolve))
    first.backend.terminalOpen('m1', 'drv_api_claude_1', 80, 24, HANDLERS)
    first.backend.terminalOpen('m2', 'drv_api_claude_1', 80, 24, HANDLERS)
    await vi.waitFor(() => expect(answers).toHaveLength(2))
    machine.asked.length = 0
    first.backend.closeTerminals()
    answers[1](5)
    await vi.waitFor(() => expect(machine.asked).toEqual([['terminal_close', { id: 5 }]]))
  })

  it('keeps no output of a terminal that no opening is waiting for', async () => {
    const callbacks = []
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke: machine.invoke, transformCallback: (callback) => callbacks.push(callback) })
    const first = await page()
    await first.backend.terminalOpen('m1', 'drv_api_claude_1', 80, 24, HANDLERS)
    const listened = machine.asked.find(([command, args]) => command === 'plugin:event|listen' && args.event === 'terminal:data')
    const emit = (id) => callbacks[listened[1].handler - 1]({ payload: { id, data: 'aGk=' } })
    emit(2)
    const onData = vi.fn()
    await first.backend.terminalOpen('m1', 'drv_api_claude_1', 80, 24, { ...HANDLERS, onData })
    expect(onData).not.toHaveBeenCalled()
    emit(2)
    expect(onData).toHaveBeenCalledTimes(1)
  })

  it('stays where it is when the page cannot hold the demonstration', async () => {
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
    const first = await page()
    vi.stubGlobal('sessionStorage', { getItem: () => null, setItem: () => { throw new Error('full') } })
    machine.asked.length = 0
    expect(await first.enterDemo(first.backend, first.fleet.settings)).toBe(false)
    expect([machine.commands(), reload.mock.calls.length]).toEqual([[], 0])
    logged.mockRestore()
  })
})

describe('the settings', () => {
  async function general() {
    const current = await page()
    const { default: SettingsDialog } = await import('../../src/components/SettingsDialog.vue')
    const { i18n } = await import('../../src/i18n')
    i18n.global.locale.value = 'fr'
    const html = await renderToString(createSSRApp(SettingsDialog).use(i18n))
    return { ...current, html }
  }

  it('keep what concerns the voice on its own page, not in General', async () => {
    const { html } = await general()
    expect(html).toContain('>Dictée<')
    expect(html).toContain('>Réponses parlées<')
    expect(html).not.toContain('>Voix<')
    expect(html).not.toContain('Mot-clé')
  })

  it('offer the demonstration', async () => {
    expect((await general()).html).toContain('aria-label="Ouvrir la démonstration"')
  })

  it('show every page from inside', async () => {
    globalThis.sessionStorage.setItem('drover.demo', '{"language":"fr"}')
    const { html } = await general()
    const { default: fr } = await import('../../src/i18n/fr.json')
    expect(html).toContain(`>${fr.settings.families.dictation}<`)
    expect(html).toContain(`>${fr.settings.families.replies}<`)
    expect(html).toContain(`>${fr.settings.families.deviceKey}<`)
  })

  it('do not offer it from inside', async () => {
    globalThis.sessionStorage.setItem('drover.demo', '{"language":"fr"}')
    expect((await general()).html).not.toContain('Ouvrir la démonstration')
  })
})
