import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createDemoBackend } from '../../src/backend/demo'
import { createTauriBackend } from '../../src/backend/tauri'
import { i18n } from '../../src/i18n'
import en from '../../src/i18n/en.json'
import fr from '../../src/i18n/fr.json'
import { claudeBox, opencodeBox } from '../../src/panes/promptWatcher'
import { isValidSessionName } from '../../src/shared/names'
import { DEFAULT_SETTINGS } from '../../src/shared/settings'

const REPLY_MS = 1400
const SHOP_MS = 20000
const NIGHTLY_MS = 60000
const SHOP = 'drv_shop_claude_1'
const SHELL = 'drv_shop_bash_2'
const API = 'drv_api_claude_1'
const SEARCH = 'drv_search_opencode_1'
const NIGHTLY = 'drv_nightly_claude_1'
const POWERSHELL = 'drv_invoices_bash_2'
const WEBSITE = 'drv_website_opencode_1'
const PHONE = { cols: 46, rows: 30 }
const LONG = 'relance tous les tests du panier puis montre-moi le diff complet avant de mettre à jour le journal des changements'
const DOWN = '\x1b[B'
const UP = '\x1b[A'
const ESC = '\x1b'
const ESCAPES = new RegExp(`${ESC}(\\[[0-9;?]*[A-Za-z]|\\][^\\x07]*\\x07|c)`, 'g')
const PHONE_VOICE = { transcriber: 'device', choices: ['off', 'device', 'server'] }
const DESKTOP_VOICE = { transcriber: 'off', choices: ['off', 'server'] }
const device = {
  dictate: async () => 'bonjour',
  dictationStop: async () => {},
  dictationCancel: async () => {}
}

vi.stubGlobal('self', globalThis)
const { Terminal } = (await import('@xterm/xterm')).default
vi.unstubAllGlobals()
const text = fr.demo
const scenes = fr.demo.scenes

function demonstration(language = 'fr', voice = PHONE_VOICE) {
  return createDemoBackend({ ...DEFAULT_SETTINGS, language }, device, voice)
}

async function everySession(backend) {
  const listed = []
  for (const machine of await backend.machinesList()) {
    for (const session of (await backend.sessionsList(machine.id)).sessions) {
      listed.push({ machine, session })
    }
  }
  return listed
}

async function tabNamed(backend, machineId, tmuxName) {
  const { sessions } = await backend.sessionsList(machineId)
  return sessions.flatMap((session) => session.tabs).find((item) => item.tmuxName === tmuxName)
}

async function open(backend, tmuxName, machineId = 'm1', size = { cols: 200, rows: 24 }) {
  let shown = ''
  const connection = await backend.terminalOpen(machineId, tmuxName, size.cols, size.rows, {
    onData: (bytes) => (shown += new TextDecoder().decode(bytes)),
    onExit: () => {}
  })
  return {
    connection,
    read: () => shown,
    since: () => {
      const from = shown.length
      return () => shown.slice(from)
    },
    type: (typed) => connection.write(new TextEncoder().encode(typed)),
    state: async () => (await tabNamed(backend, machineId, tmuxName))?.state?.name ?? null
  }
}

async function onPhone(backend, tmuxName, machineId) {
  const screen = await open(backend, tmuxName, machineId, PHONE)
  const terminal = new Terminal({ ...PHONE, allowProposedApi: true })
  let written = 0
  async function rows() {
    const next = screen.read().slice(written)
    written = screen.read().length
    const parsed = new Promise((resolve) => terminal.write(next, resolve))
    await vi.advanceTimersByTimeAsync(0)
    await parsed
    const buffer = terminal.buffer.active
    return Array.from({ length: terminal.rows }, (_, row) => buffer.getLine(buffer.viewportY + row)?.translateToString(true) ?? '')
  }
  async function box(find) {
    const seen = await rows()
    const found = find(seen, terminal.cols)
    return found && seen.slice(found.first, found.last + 1)
  }
  return {
    ...screen,
    rows,
    box,
    async resize(cols) {
      terminal.resize(cols, PHONE.rows)
      await screen.connection.resize(cols, PHONE.rows)
    }
  }
}

describe('the demonstration', () => {
  let backend

  beforeEach(() => {
    vi.useFakeTimers()
    i18n.global.locale.value = 'fr'
    backend = demonstration()
  })

  afterEach(() => {
    vi.useRealTimers()
    i18n.global.locale.value = 'en'
  })

  it('answers every call the application makes of its core', () => {
    expect(Object.keys(backend).sort()).toEqual(Object.keys(createTauriBackend()).sort())
  })

  it('shows invented machines and sessions, under names a real session may bear, in both languages', async () => {
    for (const language of ['en', 'fr']) {
      const other = demonstration(language)
      const machines = await other.machinesList()
      expect(machines).toHaveLength(5)
      expect(machines.map((machine) => machine.host).filter((host) => !host.endsWith('.example.test'))).toEqual([])
      const listed = await everySession(demonstration(language))
      expect(listed).toHaveLength(11)
      expect(listed.flatMap(({ session }) => [session.name, session.label]).filter((name) => !isValidSessionName(name.replace(/^api: /, '')))).toEqual([])
    }
    expect(Object.keys(en.demo.sessions)).toEqual(Object.keys(fr.demo.sessions))
    expect([...Object.values(en.demo.sessions), ...Object.values(fr.demo.sessions)].filter((name) => !isValidSessionName(name))).toEqual([])
  })

  it('shows keys that are not well formed, so that none could be used on a real machine', async () => {
    const status = await backend.keyStatus()
    const probe = backend.machineProbe('new.example.test', 22)
    await vi.advanceTimersByTimeAsync(400)
    const keys = [status.publicKey, (await probe).publicKey, ...(await backend.machinesList()).map((machine) => machine.hostKey)]
    for (const key of keys) {
      expect(key.split(' ')[1].length % 4).not.toBe(0)
    }
    expect(status.installCommand).toContain(status.publicKey)
    await expect(backend.openLink('https://example.test/')).rejects.toMatchObject({ code: 'demo' })
  })

  it('simulates the engine of a machine that is added, and of the one to update', async () => {
    const answered = async (call) => {
      const settled = call.then(
        () => 'ok',
        (error) => error.code
      )
      await vi.advanceTimersByTimeAsync(400)
      return settled
    }
    const form = { host: 'new.example.test', port: 22, user: 'camille' }
    expect(await answered(backend.machineTest(form))).toBe('engine_required')
    const added = await backend.machineAdd({ ...form, label: 'New' })
    expect((await backend.sessionsList(added.id)).engine.code).toBe('engine_required')
    await answered(backend.engineInstall(added.id))
    expect((await backend.sessionsList(added.id)).engine).toBeNull()
    expect(await backend.sessionsList('m2')).toMatchObject({ engine: null, outdated: true })
    await answered(backend.engineInstall('m2'))
    expect((await backend.sessionsList('m2')).outdated).toBe(false)
    expect((await backend.sessionsList('m4')).windowsBuild).toBeGreaterThan(0)
  })

  it('looks like the system it is opened on: a lock on a phone, this computer on a computer', async () => {
    const computer = demonstration('fr', DESKTOP_VOICE)
    expect([await backend.localAvailable(), await computer.localAvailable()]).toEqual([false, true])
    expect([(await backend.keyStatus()).deviceLock, (await computer.keyStatus()).deviceLock]).toEqual([true, false])
    expect((await computer.voiceGet()).transcriber).toBe('server')
    expect((await backend.voiceGet()).transcriber).toBe('device')
  })

  it('answers what is typed with a prepared reply, after working for a moment', async () => {
    const screen = await open(backend, SHOP)
    expect(screen.read()).toContain(scenes.shop.plan)
    expect(screen.read()).toContain(text.working)
    await screen.type('bonjour')
    const answered = screen.since()
    await screen.type('\r')
    expect(await screen.state()).toBe('working')
    await vi.advanceTimersByTimeAsync(REPLY_MS)
    expect(await screen.state()).toBe('done')
    expect(answered()).toContain('❯ bonjour')
    expect(answered()).toContain(text.reply1)
    expect(answered()).toContain('\x1b]7501;')
    expect(await backend.tabReply('m1', SHOP, 'take')).toBe(text.reply1)
  })

  it('takes a new message in place of the one it was answering', async () => {
    const screen = await open(backend, SHOP)
    await screen.type('un\r')
    await vi.advanceTimersByTimeAsync(REPLY_MS / 2)
    await screen.type('deux\r')
    await vi.advanceTimersByTimeAsync(REPLY_MS)
    expect(screen.read()).not.toContain(text.reply1)
    expect(screen.read()).toContain(text.reply2)
  })

  it.each([
    ['1', 'yes'],
    ['2', 'yes'],
    ['\r', 'yes'],
    ['3', 'no'],
    ['\x1b', 'no'],
    ['\x03', 'no'],
    [`${DOWN}\r`, 'yes'],
    [`${DOWN}${DOWN}\r`, 'no'],
    [`${DOWN}${DOWN}${DOWN}${UP}\r`, 'yes']
  ])('reads %j as the answer to the permission it asks for', async (typed, answer) => {
    const screen = await open(backend, API)
    expect(screen.read()).toContain(text.menu.question)
    expect(screen.read()).toContain('npm run migrate')
    expect(await screen.state()).toBe('waiting')
    await screen.type(typed)
    expect(await screen.state()).toBe('working')
    await vi.advanceTimersByTimeAsync(REPLY_MS)
    expect(screen.read()).toContain(scenes.api[answer])
    expect(await screen.state()).toBe('done')
  })

  it('moves the mark of the menu with the arrows, and ignores other keys', async () => {
    const screen = await open(backend, API)
    const moved = screen.since()
    await screen.type(DOWN)
    expect(moved()).toContain(`❯ 2. ${text.menu.always}`)
    await screen.type('x4 \x7f')
    expect(await screen.state()).toBe('waiting')
  })

  it('offers no prompt while the menu is up, and one again once answered', async () => {
    const screen = await onPhone(backend, API)
    expect(await screen.box(claudeBox)).toBeNull()
    await screen.type('1')
    await vi.advanceTimersByTimeAsync(REPLY_MS)
    expect(await screen.box(claudeBox)).not.toBeNull()
    expect((await screen.rows()).join(' ')).not.toContain(text.menu.question)
  })

  it('is stopped by Escape while it works', async () => {
    const screen = await open(backend, SHOP)
    await screen.type('\x1b')
    expect(screen.read()).toContain(text.interrupted)
    expect(await screen.state()).toBeNull()
    await screen.type('encore\r\x03')
    await vi.advanceTimersByTimeAsync(REPLY_MS)
    expect(screen.read()).not.toContain(text.reply1)
  })

  it('keeps accented letters whole, erases them whole and ignores the arrows', async () => {
    const screen = await open(backend, SHOP)
    const bytes = new TextEncoder().encode('été')
    await screen.connection.write(bytes.slice(0, 1))
    await screen.connection.write(bytes.slice(1))
    await screen.type(`é\x7f${UP}\x1b[D\r`)
    expect(screen.read()).toContain('❯ été\r\n')
  })

  it('runs no command in a shell tab, and answers two of them with a fixed text', async () => {
    const screen = await open(backend, SHELL)
    await screen.type('rm -rf build\r')
    expect(screen.read()).toContain('~/shop $ rm -rf build\r\n')
    expect(screen.read()).toContain(text.shell)
    await screen.type('git status\rls\r')
    expect(screen.read()).toContain('nothing to commit, working tree clean')
    expect(screen.read()).toContain('package.json')
    const windows = await open(backend, POWERSHELL, 'm4')
    expect(windows.read()).toContain('PS C:\\Users\\camille> ')
  })

  it.each([
    ['claude', claudeBox],
    ['opencode', opencodeBox]
  ])('opens a shell in a new session, where typing %s starts that agent', async (agent, find) => {
    const session = await backend.sessionCreate('m1')
    const name = session.tabs[0].tmuxName
    const screen = await onPhone(backend, name)
    await screen.type(`${agent}\r`)
    expect((await tabNamed(backend, 'm1', name)).kind).toBe(agent)
    expect(await screen.box(find)).not.toBeNull()
    await screen.type('salut\r')
    await vi.advanceTimersByTimeAsync(REPLY_MS)
    expect((await screen.rows()).join(' ')).toContain('Cette réponse est préparée.')
  })

  it('shows the same conversation again, after the session is renamed too', async () => {
    const first = await open(backend, SHOP)
    await first.type('bonjour\r')
    await vi.advanceTimersByTimeAsync(REPLY_MS)
    await first.connection.close()
    await backend.sessionRename('m1', 'shop', 'vitrine')
    const second = await open(backend, 'drv_vitrine_claude_1')
    expect(second.read()).toContain('❯ bonjour')
    expect(second.read()).toContain(text.reply1)
  })

  it('draws itself again for another width', async () => {
    const screen = await open(backend, SHOP)
    const redrawn = screen.since()
    await screen.connection.resize(40, 24)
    expect(redrawn()).toContain('\x1bc')
    expect(redrawn()).toContain('─'.repeat(40))
    expect(redrawn()).not.toContain('─'.repeat(41))
  })

  it('breaks its lines between words, keeping a French question mark with its word', async () => {
    const screen = await open(backend, SHOP)
    await screen.type('est-ce que ça marche ?\r')
    const redrawn = screen.since()
    await screen.connection.resize(21, 24)
    expect(redrawn()).toContain('❯ est-ce que ça\r\n  marche ?\r\n')
  })

  it.each(['en', 'fr'])('keeps every row within 40 columns in %s', async (language) => {
    i18n.global.locale.value = language
    const other = demonstration(language)
    const screens = []
    const listed = await everySession(other)
    const woken = other.machineReconnect('m5')
    await vi.advanceTimersByTimeAsync(400)
    await woken
    for (const { machine, session } of listed) {
      for (const item of session.tabs) {
        screens.push(await open(other, item.tmuxName, machine.id, { cols: 40, rows: 40 }))
      }
    }
    expect(screens.length).toBeGreaterThan(11)
    await vi.advanceTimersByTimeAsync(NIGHTLY_MS)
    for (const screen of screens) {
      await screen.type('3')
    }
    await vi.advanceTimersByTimeAsync(REPLY_MS)
    const rows = screens.flatMap((screen) => screen.read().replace(ESCAPES, '').split(/[\r\n]+/))
    expect(rows.filter((row) => [...row].length > 40)).toEqual([])
  })

  it('finishes one task and asks for one permission by itself, once each', async () => {
    const shop = await open(backend, SHOP)
    await vi.advanceTimersByTimeAsync(SHOP_MS - 1)
    expect(await shop.state()).toBe('working')
    await vi.advanceTimersByTimeAsync(1)
    expect(await shop.state()).toBe('done')
    expect(shop.read()).toContain(scenes.shop.end)
    expect((await tabNamed(backend, 'm3', NIGHTLY)).state.name).toBe('working')
    await vi.advanceTimersByTimeAsync(NIGHTLY_MS - SHOP_MS)
    expect((await tabNamed(backend, 'm3', NIGHTLY)).state).toMatchObject({ name: 'waiting', kind: 'permission' })
    const nightly = await open(backend, NIGHTLY, 'm3')
    expect(nightly.read()).toContain('git push origin nightly')
    expect(vi.getTimerCount()).toBe(0)
  })

  it('lets the one who acts first win over what would happen by itself', async () => {
    const shop = await open(backend, SHOP)
    await shop.type('bonjour\r')
    const nightly = await open(backend, NIGHTLY, 'm3')
    await nightly.type('\x1b')
    await vi.advanceTimersByTimeAsync(NIGHTLY_MS)
    expect(shop.read()).not.toContain(scenes.shop.end)
    expect(nightly.read()).not.toContain(text.menu.question)
    expect(await nightly.state()).toBeNull()
  })

  it('has a laptop that falls asleep after its first listing, until it is retried', async () => {
    expect((await backend.sessionsList('m5')).sessions).toHaveLength(1)
    await expect(backend.sessionsList('m5')).rejects.toMatchObject({ code: 'timeout' })
    await expect(open(backend, WEBSITE, 'm5')).rejects.toMatchObject({ code: 'timeout' })
    const woken = backend.machineReconnect('m5')
    await vi.advanceTimersByTimeAsync(400)
    await woken
    expect((await backend.sessionsList('m5')).sessions).toHaveLength(1)
    expect((await open(backend, WEBSITE, 'm5')).read()).toContain(scenes.website.end)
  })

  it('gives a tab added there a conversation of its own', async () => {
    const added = await backend.tabCreate('m1', 'shop', 'claude', SHOP)
    const screen = await open(backend, added.tmuxName)
    expect(screen.read()).not.toContain(scenes.shop.plan)
    await screen.type('salut\r')
    await vi.advanceTimersByTimeAsync(REPLY_MS)
    expect(screen.read()).toContain(text.reply1)
  })

  describe.each([
    ['Claude Code', SHOP, 'm1', claudeBox, (row) => row.slice(2), 1],
    ['OpenCode', SEARCH, 'm2', opencodeBox, (row) => row.slice(5), 2]
  ])('on a phone, in the prompt of %s', (agent, tmuxName, machineId, find, typed, emptyRows) => {
    const written = (box) => box.map(typed).join(' ').replace(/\s+/g, ' ').trim()

    it('shows a box the send arrow can be offered on, empty at first', async () => {
      const screen = await onPhone(backend, tmuxName, machineId)
      const box = await screen.box(find)
      expect(box).not.toBeNull()
      expect(written(box)).toBe('')
    })

    it('wraps a long text between words, shows all of it, and empties the box on Enter', async () => {
      const screen = await onPhone(backend, tmuxName, machineId)
      await screen.type(LONG)
      const box = await screen.box(find)
      expect(box.length).toBeGreaterThan(emptyRows)
      expect(written(box)).toBe(LONG)
      await screen.type('\r')
      expect(written(await screen.box(find))).toBe('')
      expect((await screen.rows()).join(' ')).toContain(agent === 'OpenCode' ? '┃  relance tous les tests' : '❯ relance tous les tests')
      await vi.advanceTimersByTimeAsync(REPLY_MS)
      expect((await screen.rows()).join(' ')).toContain('Cette réponse est préparée.')
      expect(written(await screen.box(find))).toBe('')
      expect((await screen.rows()).filter((row) => row.includes('╹') || row.startsWith('──')).length).toBe(agent === 'OpenCode' ? 1 : 2)
    })

    it('keeps one box through erasing and another width', async () => {
      const screen = await onPhone(backend, tmuxName, machineId)
      await screen.type(LONG)
      await screen.type('\x7f'.repeat(LONG.length - 7))
      expect(written(await screen.box(find))).toBe('relance')
      await screen.type(LONG.slice(7))
      await screen.resize(38)
      expect(written(await screen.box(find))).toBe(LONG)
      expect((await screen.rows()).filter((row) => row.includes('╹') || row.startsWith('──')).length).toBe(agent === 'OpenCode' ? 1 : 2)
    })
  })

  it('draws the box once for a text that arrives at once', async () => {
    let writes = 0
    const connection = await backend.terminalOpen('m1', SHOP, PHONE.cols, PHONE.rows, { onData: () => (writes += 1), onExit: () => {} })
    writes = 0
    await connection.write(new TextEncoder().encode(LONG))
    expect(writes).toBe(1)
  })

  it('keeps the end of a text taller than the screen in view', async () => {
    const screen = await onPhone(backend, SHOP)
    await screen.type(`${'mot '.repeat(600)}fin`)
    const box = await screen.box(claudeBox)
    expect(box).toHaveLength(PHONE.rows - 6)
    expect(box.at(-1)).toContain('fin')
  })
})
