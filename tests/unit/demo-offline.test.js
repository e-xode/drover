import { readFileSync, readdirSync } from 'node:fs'
import { afterEach, describe, expect, it, vi } from 'vitest'

const SOURCES = new URL('../../src/', import.meta.url)
const SHOP = 'drv_shop_claude_1'
const SHELL = 'drv_shop_bash_2'
const ANDROID = 'Mozilla/5.0 (Linux; Android 14; wv)'
const SPOKEN_MS = 5000
const DESKTOP = 'Mozilla/5.0 (X11; Linux x86_64)'
const PHONE_VOICE = { transcriber: 'device', choices: ['off', 'device', 'server'] }
const DEVICE = {
  clipboardRead: ['clipboard_read'],
  dictate: ['dictation_start'],
  dictationStop: ['dictation_stop'],
  dictationCancel: ['dictation_cancel'],
  listenFreely: ['listening_start'],
  listenFreelyStop: ['listening_stop'],
  listenFreelyHush: ['listening_hush'],
  speechDevice: ['speech_device'],
  windowFullscreen: ['window_fullscreen']
}

const CALLS = {
  openLink: ['https://example.test/'],
  clipboardRead: [],
  keyStatus: [],
  keyCreate: ['a passphrase', false],
  keyUnlock: ['a passphrase'],
  keyPick: [],
  keyPickDrop: [],
  keyCandidates: [],
  keyImport: [{ path: '/tmp/id_example', filePassphrase: '', passphrase: '', replace: true }],
  keyList: [],
  keyAdd: [{ path: '/tmp/id_example', filePassphrase: '' }],
  keyPreview: [{ path: '/tmp/id_example', filePassphrase: '' }],
  keyRelease: ['id_example'],
  machineTest: [{ host: 'new.example.test', port: 22, user: 'demo' }],
  machineUpdate: ['m1', { host: 'dev.example.test', port: 22, user: 'demo' }],
  machineReconnect: ['m1'],
  machineCheck: ['m1'],
  settingsGet: [],
  settingsLanguage: ['en'],
  themeGet: [],
  themeChoose: ['day'],
  themeCustomize: [{}],
  machinesList: [],
  machineProbe: ['new.example.test', 22],
  machineAdd: [{ label: 'New', host: 'new.example.test', port: 22, user: 'demo' }],
  localAvailable: [],
  machineAddLocal: ['This computer'],
  machineRemove: ['m3'],
  machineTrustHostKey: ['m1'],
  imageUpload: ['m1', new Uint8Array([1])],
  voiceGet: [],
  voiceChoose: ['device'],
  voiceAddress: [{ address: 'https://voice.example.test/v1', model: '' }],
  voiceKey: ['example-key', 'https://voice.example.test/v1'],
  voiceTest: [],
  voiceOutput: [],
  watchMinimised: [() => {}],
  dictate: ['en'],
  dictationStop: [],
  dictationCancel: [],
  listenFreely: ['en'],
  listenFreelyStop: [true],
  listenFreelyHush: [750],
  speechGet: [],
  speechChoose: ['off'],
  speechAddress: [{ address: 'https://voice.example.test/v1', model: '', name: '' }],
  speechKey: ['example-key', 'https://voice.example.test/v1'],
  speechTest: [],
  speechFetch: ['The tests pass.', 'en'],
  speechCancel: [],
  speechSpeak: ['The tests pass.', 'en'],
  speechHush: [],
  speechPlayable: [],
  speechPlay: [new ArrayBuffer(844)],
  speechDevice: [],
  tabReply: ['m1', SHOP, 'arm'],
  windowFullscreen: [true],
  engineInstall: ['m1'],
  engineUpdate: ['m1'],
  hooksList: ['m1'],
  hookSet: ['m1', 'grok', true],
  sessionsList: ['m1'],
  machineRename: ['m1', 'Renamed'],
  sessionRename: ['m2', 'search', 'search-two'],
  sessionHide: ['m1', 'api', true],
  sessionDelete: ['m2', 'search-two'],
  machinesOrder: [['m2', 'm1']],
  sessionsOrder: ['m1', ['api', 'shop']],
  tabsOrder: ['m1', 'shop', [SHELL, SHOP]],
  sessionCreate: ['m1', 80, 24],
  tabCreate: ['m1', 'shop', 'opencode', SHOP, 80, 24],
  tabRename: ['m1', SHOP, 'Renamed'],
  tabKill: ['m1', SHELL],
  terminalOpen: ['m1', SHOP, 80, 24, { onData: () => {}, onExit: () => {} }],
  closeTerminals: []
}

function storageOf(entries) {
  const kept = new Map(Object.entries(entries))
  return { getItem: (key) => kept.get(key) ?? null, setItem: (key, value) => kept.set(key, value), removeItem: (key) => kept.delete(key) }
}

function recordNetwork(reached, { userAgent, invoked }) {
  const record =
    (name, answer) =>
    (...args) => {
      reached.push([name, ...args])
      return answer
    }
  const recorded = (name) =>
    class {
      constructor(...args) {
        reached.push([name, ...args])
      }
    }
  vi.stubGlobal('window', globalThis)
  vi.stubGlobal('fetch', record('fetch', Promise.resolve()))
  vi.stubGlobal('XMLHttpRequest', recorded('XMLHttpRequest'))
  vi.stubGlobal('WebSocket', recorded('WebSocket'))
  vi.stubGlobal('EventSource', recorded('EventSource'))
  vi.stubGlobal('open', record('open'))
  vi.stubGlobal('navigator', { language: 'fr-FR', userAgent, sendBeacon: record('sendBeacon', true) })
  vi.stubGlobal('__TAURI_INTERNALS__', {
    invoke: (command, args) => {
      reached.push(['invoke', command, args])
      return Promise.resolve(invoked[command])
    },
    transformCallback: () => 1
  })
}

async function opened(flag, { userAgent = ANDROID, invoked = {} } = {}) {
  const reached = []
  vi.resetModules()
  recordNetwork(reached, { userAgent, invoked })
  vi.stubGlobal('sessionStorage', storageOf(flag ? { 'drover.demo': '{"language":"fr"}' } : {}))
  const { backend, openBackend } = await import('../../src/backend')
  await openBackend()
  return { backend, reached }
}

const commandsOf = (reached) => reached.map(([, command]) => command)

async function useTheMicrophone(backend) {
  const dictated = backend.dictate('fr').catch(() => {})
  const listened = backend.listenFreely('fr').catch(() => {})
  await vi.advanceTimersByTimeAsync(60000)
  await backend.dictationStop()
  await backend.listenFreelyStop()
  await backend.dictationCancel()
  await Promise.all([dictated, listened])
}

function importsFrom(file, seen = new Set()) {
  if (seen.has(file.href)) {
    return []
  }
  seen.add(file.href)
  const source = readFileSync(file, 'utf8')
  return [...source.matchAll(/(?:from\s+|import\(\s*|import\s+)'([^']+)'/g)].flatMap(([, name]) => {
    if (!name.startsWith('.')) {
      return [name]
    }
    const found = ['', '.js', '/index.js'].map((end) => new URL(`${name}${end}`, file)).find(isFile)
    return found.pathname.endsWith('.js') ? [name, ...importsFrom(found, seen)] : [name]
  })
}

function isFile(url) {
  try {
    readFileSync(url)
    return true
  } catch {
    return false
  }
}

function sourcesUnder(directory) {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) =>
    entry.isDirectory() ? sourcesUnder(new URL(`${entry.name}/`, directory)) : [new URL(entry.name, directory)]
  )
}

describe('the demonstration stays on the device', () => {
  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  })

  it('reaches neither the network nor the core, whatever is called, but for what stays on an Android phone', async () => {
    vi.useFakeTimers()
    const { backend, reached } = await opened(true, { invoked: { voice_get: PHONE_VOICE } })
    expect(commandsOf(reached)).toEqual(['voice_get'])
    expect(Object.keys(CALLS).sort()).toEqual(Object.keys(backend).sort())
    for (const [name, args] of Object.entries(CALLS)) {
      const before = reached.length
      const pending = Promise.resolve(backend[name](...args)).catch((error) => error)
      await vi.advanceTimersByTimeAsync(name === 'speechSpeak' ? SPOKEN_MS : 400)
      const result = name === 'listenFreely' ? null : await pending
      if (name === 'terminalOpen') {
        await result.write(new TextEncoder().encode('https://example.test/\r'))
        await result.resize(40, 24)
        await vi.runAllTimersAsync()
        await result.close()
      }
      const commands = commandsOf(reached.slice(before))
      expect([name, commands]).toEqual([name, DEVICE[name] ?? []])
    }
    expect((await backend.voiceGet()).transcriber).toBe('device')
  })

  it('says in the demonstration that the output is not known, so that no reading is watched', async () => {
    const { backend, reached } = await opened(true, { invoked: { voice_get: PHONE_VOICE } })
    expect(await backend.voiceOutput()).toEqual({ kind: 'unknown', cancels: false, name: '' })
    expect(commandsOf(reached)).toEqual(['voice_get'])
  })

  it.each([
    ['recording', ['dictation_start', 'dictation_heard']],
    ['sheet', ['dictation_start', 'dictate']]
  ])('hands the core nothing but the language when the phone answers %s', async (answer, commands) => {
    const { backend, reached } = await opened(true, { invoked: { voice_get: PHONE_VOICE, dictation_start: answer } })
    const asked = reached.length
    await backend.dictate('fr')
    const made = reached.slice(asked)
    expect(made.map(([name, command]) => [name, command])).toEqual(commands.map((command) => ['invoke', command]))
    expect(made[0][2]).toEqual({ language: 'fr', live: expect.any(Object) })
    expect(Object.keys(made[1][2] ?? {}).filter((key) => key !== 'language')).toEqual([])
  })

  it('opens the microphone of a phone set to « This phone », both there and in the demonstration', async () => {
    vi.useFakeTimers()
    const { backend, reached } = await opened(true, { invoked: { voice_get: PHONE_VOICE } })
    await useTheMicrophone(backend)
    expect(commandsOf(reached)).toEqual(expect.arrayContaining(['dictation_start', 'listening_start']))
  })

  it('stops opening it once another transcriber is chosen in the demonstration', async () => {
    vi.useFakeTimers()
    const { backend, reached } = await opened(true, { invoked: { voice_get: PHONE_VOICE } })
    for (const chosen of ['server', 'off']) {
      await backend.voiceChoose(chosen)
      await useTheMicrophone(backend)
    }
    expect(commandsOf(reached)).toEqual(['voice_get'])
  })

  it.each([
    ['a phone saved on « Online »', ANDROID, { transcriber: 'server', choices: ['off', 'device', 'server'] }],
    ['a phone saved with voice to text off', ANDROID, { transcriber: 'off', choices: ['off', 'device', 'server'] }],
    ['a computer with a server set up', DESKTOP, { transcriber: 'server', choices: ['off', 'server'] }],
    ['a computer with voice to text off', DESKTOP, { transcriber: 'off', choices: ['off', 'server'] }],
    ['a device whose setting cannot be read', ANDROID, { then: (_, refuse) => refuse(new Error('unread')) }]
  ])('never opens the microphone on %s, whatever is chosen there', async (_, userAgent, saved) => {
    vi.useFakeTimers()
    const logged = vi.spyOn(console, 'error').mockImplementation(() => {})
    const { backend, reached } = await opened(true, { userAgent, invoked: { voice_get: saved } })
    for (const chosen of (await backend.voiceGet()).choices) {
      await backend.voiceChoose(chosen)
      await useTheMicrophone(backend)
    }
    expect(commandsOf(reached)).toEqual(['voice_get'])
    logged.mockRestore()
  })

  it('opens without waiting for ever for a voice setting that is never answered', async () => {
    vi.useFakeTimers()
    const opening = opened(true, { invoked: { voice_get: new Promise(() => {}) } })
    await vi.advanceTimersByTimeAsync(2000)
    const { backend, reached } = await opening
    await useTheMicrophone(backend)
    expect(commandsOf(reached)).toEqual(['voice_get'])
  })

  it('would be seen calling the core without the demonstration', async () => {
    const { backend, reached } = await opened(false)
    await backend.keyStatus()
    expect(reached.map(([name, command]) => [name, command])).toEqual([['invoke', 'key_status']])
  })

  it('imports nothing of Tauri, which only the native backend does', () => {
    const imported = importsFrom(new URL('backend/demo.js', SOURCES))
    expect(imported).toContain('./mock')
    expect(imported.filter((name) => name.startsWith('@tauri-apps') || name.endsWith('tauri'))).toEqual([])
    const native = sourcesUnder(SOURCES)
      .filter((file) => /\.(js|vue)$/.test(file.pathname) && readFileSync(file, 'utf8').includes('@tauri-apps'))
      .map((file) => file.pathname.slice(SOURCES.pathname.length))
    expect(native).toEqual(['backend/tauri.js'])
  })
})
