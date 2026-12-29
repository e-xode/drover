import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createDemoBackend } from '../../src/backend/demo'
import { createTauriBackend } from '../../src/backend/tauri'
import { i18n } from '../../src/i18n'
import en from '../../src/i18n/en.json'
import fr from '../../src/i18n/fr.json'
import { isValidSessionName } from '../../src/shared/names'
import { DEFAULT_SETTINGS } from '../../src/shared/settings'

const REPLY_MS = 1400
const SHOP = 'drv_boutique_claude_1'
const SHELL = 'drv_boutique_bash_2'
const API = 'drv_api-clients_claude_1'
const text = fr.demo

async function tabNamed(backend, machineId, tmuxName) {
  const { sessions } = await backend.sessionsList(machineId)
  return sessions.flatMap((session) => session.tabs).find((item) => item.tmuxName === tmuxName)
}

async function open(backend, tmuxName, machineId = 'm1') {
  let shown = ''
  const connection = await backend.terminalOpen(machineId, tmuxName, 200, 24, {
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

describe('the demonstration', () => {
  let backend

  beforeEach(() => {
    vi.useFakeTimers()
    i18n.global.locale.value = 'fr'
    backend = createDemoBackend({ ...DEFAULT_SETTINGS, language: 'fr' })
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
      const other = createDemoBackend({ ...DEFAULT_SETTINGS, language })
      const machines = await other.machinesList()
      expect(machines.map((machine) => machine.host).filter((host) => !host.endsWith('.example.test'))).toEqual([])
      const names = []
      for (const machine of machines) {
        names.push(...(await other.sessionsList(machine.id)).sessions.map((session) => session.name))
      }
      expect(names).toHaveLength(4)
      expect(names.filter((name) => !isValidSessionName(name))).toEqual([])
    }
    expect(Object.values(en.demo.sessions).filter((name) => !isValidSessionName(name))).toEqual([])
  })

  it('gives no key that could be copied to a real machine', async () => {
    expect(await backend.keyStatus()).toMatchObject({ state: 'ready', publicKey: null, installCommand: null })
    expect(backend.dictates()).toBe(false)
    await expect(backend.openLink('https://example.test/')).rejects.toMatchObject({ code: 'demo' })
  })

  it('answers what is typed with a prepared reply, after working for a moment', async () => {
    const screen = await open(backend, SHOP)
    expect(screen.read()).toContain(text.shop)
    await screen.type('bonjour')
    const answered = screen.since()
    await screen.type('\r')
    expect(await screen.state()).toBe('working')
    await vi.advanceTimersByTimeAsync(REPLY_MS)
    expect(await screen.state()).toBe('done')
    expect(answered()).toContain('❯ bonjour')
    expect(answered()).toContain(text.reply1)
    expect(answered()).toContain('\x1b]7501;')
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
    ['\r', 'yes'],
    ['oui\r', 'yes'],
    ['2', 'no'],
    ['\x1b', 'no'],
    ['Non\r', 'no']
  ])('reads %j as the answer to the question', async (typed, answer) => {
    const screen = await open(backend, API)
    expect(screen.read()).toContain(text.apiAsk)
    expect(await screen.state()).toBe('waiting')
    await screen.type(typed)
    await vi.advanceTimersByTimeAsync(REPLY_MS)
    expect(screen.read()).toContain(text[answer])
    expect(await screen.state()).toBe('done')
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
    await screen.type('é\x7f\x1b[A\x1b[D\r')
    expect(screen.read()).toContain('❯ été\r\n')
  })

  it('runs no command in a shell tab', async () => {
    const screen = await open(backend, SHELL)
    await screen.type('rm -rf build\r')
    expect(screen.read()).toContain('$ rm -rf build\r\n')
    expect(screen.read()).toContain(text.shell)
  })

  it('shows the same conversation again, after the session is renamed too', async () => {
    const first = await open(backend, SHOP)
    await first.type('bonjour\r')
    await vi.advanceTimersByTimeAsync(REPLY_MS)
    await first.connection.close()
    await backend.sessionRename('m1', 'boutique', 'vitrine')
    const second = await open(backend, 'drv_vitrine_claude_1')
    expect(second.read()).toContain('❯ bonjour')
    expect(second.read()).toContain(text.reply1)
    expect(second.read()).toContain('vitrine · démonstration')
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
    const screen = await open(backend, API)
    const redrawn = screen.since()
    await screen.connection.resize(38, 24)
    expect(redrawn()).toContain('C’est corrigé. Je mets à jour le\r\n  journal ?\r\n')
  })

  it('gives a tab added there a conversation of its own', async () => {
    const added = await backend.tabCreate('m1', 'boutique', 'claude', SHOP)
    const screen = await open(backend, added.tmuxName)
    expect(screen.read()).not.toContain(text.shop)
    await screen.type('salut\r')
    await vi.advanceTimersByTimeAsync(REPLY_MS)
    expect(screen.read()).toContain(text.reply1)
  })
})
