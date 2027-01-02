import { NO_OUTPUT } from '../shared/interrupting'
import { textToBytes } from '../shared/bytes'
import { DEFAULT_LIMITS } from '../shared/dictationLimits'
import { suggestSessionName } from '../shared/names'
import { inOrder } from '../shared/order'
import { DEFAULT_SETTINGS } from '../shared/settings'
import { appearanceOf, customOf, customProblem, shippedAppearance } from '../shared/theme'
import { silentWave, waveMilliseconds } from './silentWave'
import { CUSTOM, DEFAULT_THEME, THEME_NAMES } from '../shared/themes'

const PUBLIC_KEY = 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIPreviewOnlyNotARealKeyPreviewOnlyNotAReal drover'
const HOST_KEY = 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIPreviewHostKeyPreviewHostKeyPreviewHostK'
const IMPORTED_KEY = 'ssh-rsa AAAAB3NzaC1yc2EAAAAPreviewOnlyNotARealKeyPreviewOnlyNotARealKey dev@laptop'
const PICKED_PATH = 'picked:preview'
const FILE_PASSPHRASE = 'preview-passphrase'
const CANDIDATES = [
  { name: 'id_ed25519', path: '/home/dev/.ssh/id_ed25519', encrypted: false },
  { name: 'id_rsa', path: '/home/dev/.ssh/id_rsa', encrypted: true }
]
const FINGERPRINT = 'SHA256:PreviewPreviewPreviewPreviewPreviewPreview0'
const TYPED_NAME = /^[^|\p{Cc}]{1,32}$/u
const CHECK_COMMAND = 'ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub'
const WINDOWS_CHECK_COMMAND = 'ssh-keygen -lf C:\\ProgramData\\ssh\\ssh_host_ed25519_key.pub'

function fail(code, message) {
  return Promise.reject({ code, message: message || code })
}

function freeName(base, others) {
  const stem = base || 'session'
  const taken = new Set(others.map((item) => item.name))
  let name = stem
  for (let number = 2; taken.has(name); number += 1) {
    name = `${stem.slice(0, 29)}-${number}`
  }
  return name
}

export function tab(session, kind, index, idleSeconds, directory = '/home/dev', engine = true) {
  return { tmuxName: `drv_${session}_${kind}_${index}`, kind, index, attached: false, idleSeconds, title: '', directory, engine, state: null }
}

export function inState(name, kind, since, item) {
  return { ...item, state: { name, kind: kind || null, since } }
}

function running(kind, item) {
  return { ...item, kind }
}

export function machine(id, label, host, user) {
  return { id, label, host, port: 22, user, hostKey: HOST_KEY, hostKeyFingerprint: FINGERPRINT, local: false, signIn: 'key' }
}

function everyState(machines, sessions) {
  const api = sessions.m1[0]
  api.tabs.push(inState('waiting', 'question', 1002, tab('api', 'opencode', 3, 40)), inState('done', '', 1003, { ...tab('api', 'bash', 4, 200), title: 'tests' }))
  sessions.m1.push(
    { name: 'docs', label: 'docs', tabs: [inState('done', '', 1004, tab('docs', 'claude', 1, 600))] },
    { name: 'billing', label: 'billing', tabs: [inState('failed', '', 1005, tab('billing', 'claude', 1, 700)), tab('billing', 'bash', 2, 900)] },
    { name: 'notes', label: 'notes', tabs: [tab('notes', 'bash', 1, 900)] }
  )
  sessions.m2 = [
    { name: 'release', label: 'release', tabs: [inState('waiting', 'permission', 1006, tab('release', 'claude', 1, 30)), tab('release', 'bash', 2, 900)] },
    { name: 'logs', label: 'logs', tabs: [tab('logs', 'bash', 1, 900)] }
  ]
  machines.push(machine('m8', 'Runner', 'runner.example.test', 'ci'), machine('m9', 'Workshop', 'slow.example.test', 'me'))
  sessions.m8 = [
    { name: 'nightly', label: 'nightly', tabs: [inState('working', '', 1007, tab('nightly', 'claude', 1, 2))] },
    { name: 'bench', label: 'bench', tabs: [inState('done', '', 1008, tab('bench', 'opencode', 1, 400))] }
  ]
  sessions.m9 = []
}

function otherAgents() {
  return {
    name: 'agents',
    label: 'agents',
    tabs: [
      inState('working', '', 1009, running('codex', tab('agents', 'bash', 1, 3))),
      inState('waiting', 'permission', 1010, running('copilot', tab('agents', 'bash', 2, 20))),
      running('grok', tab('agents', 'bash', 3, 500)),
      running('mastracode', tab('agents', 'bash', 4, 800))
    ]
  }
}

function only(name, count) {
  return Array.from({ length: count }, (_, index) => {
    const session = `${name}-${index + 1}`
    return { name: session, label: session, tabs: [inState(name, '', 2000 + index, tab(session, 'claude', 1, 5))] }
  })
}

const FINISHED_SINCE = 3000

function finished(item) {
  return item.state?.name === 'working' ? inState('done', '', FINISHED_SINCE, item) : { ...item }
}

const NOTICED_SINCE = 4000
const ASKING_SINCE = 1007

function noticed(params) {
  const steps = (params.get('notice') || '').split(',').filter(Boolean)
  return steps.map((step, index) => {
    const [session, name, kind, read] = step.split(':')
    return { session, name, kind, read: Number(read) || 2, since: NOTICED_SINCE + index }
  })
}

function withNotices(steps, read, session) {
  const last = steps.filter((step) => step.session === session.name && step.read <= read).pop()
  return last ? { ...session, tabs: session.tabs.map((item, index) => (index === 0 ? inState(last.name, last.kind, last.since, item) : item)) } : session
}

const LANGUAGES = ['auto', 'en', 'fr']
const LOST_AFTER_MS = 600
const LOST_LISTINGS = 3
const DICTATED = { en: 'run the tests again, then show me the diff', fr: 'relance les tests puis montre-moi le diff' }
const SHEET_CLOSED_MS = 1500
const TRANSCRIBED_AFTER_MS = 1500
export const VOICE_ADDRESS = 'https://voice.example.test/v1'
export const SPEECH_ADDRESS = 'https://speech.example.test/v1'
const VISIBLE_KEY = /^[\x21-\x7e]{1,512}$/
const MOST_ADDRESS = 500
const SERVER_VOICES = ['server', 'refused', 'unreachable', 'noaddress', 'nokey', 'paused']
const KEYLESS_VOICES = ['noaddress', 'nokey']
const SPOKEN_MS_PER_CHARACTER = 65
const TURN_MS = 800
const FIRST_TURN = 5000
const STATE_REPORT = '\x1b]7501;preview\x07'
const LONG_SENTENCE = { en: 'Here is one more thing I changed in the project.', fr: 'Voici encore une chose que j’ai changée dans le projet.' }
const ANSWERS = {
  text: {
    en: 'I fixed the export: it wrote nothing when the list was empty. The 42 tests pass.',
    fr: 'C’est corrigé : l’export n’écrivait rien quand la liste était vide. Les 42 tests passent.'
  },
  code: {
    en: 'The fix is one line in `src/shared/export.js`:\n\n```js\nif (!rows.length) return header\n```\n\n| Test | Result |\n|---|---|\n| export | passes |',
    fr: 'La correction tient en une ligne de `src/shared/export.js` :\n\n```js\nif (!rows.length) return header\n```\n\n| Test | Résultat |\n|---|---|\n| export | réussi |'
  }
}
const PARTIAL_EVERY_MS = 400
const FREE_RETRY_MS = 1000
const OUTPUTS = {
  headset: { kind: 'headset', cancels: true, name: 'Example headset' },
  speakers: { kind: 'speakers', cancels: true, name: 'Example speakers' },
  uncancelled: { kind: 'speakers', cancels: false, name: 'Example speakers' }
}
const HEARD_AFTER_MS = 1200
const HEARD_MS = { voice: 600, echo: 600, short: 300 }
const CLIPBOARD = 'npm run lint\nnpm run test:run\n'
const PARTIALS = {
  en: ['run the text', 'run the tests again then', 'run the tests again, then show me'],
  fr: ['relance l’été', 'relance les tests puis', 'relance les tests puis montre-moi']
}

function speak(language, partial, quiet, silence) {
  const coming = [...(PARTIALS[language] || PARTIALS.en)]
  let timer = null
  function next() {
    partial(coming.shift())
    if (coming.length) {
      timer = setTimeout(next, PARTIAL_EVERY_MS)
    } else if (quiet) {
      timer = setTimeout(quiet, silence)
    }
  }
  timer = setTimeout(next, PARTIAL_EVERY_MS)
  return () => clearTimeout(timer)
}

function previewVoice(params) {
  const asked = params.get('voice')
  const touch = Boolean(globalThis.matchMedia?.('(pointer: coarse)').matches)
  const server = SERVER_VOICES.includes(asked)
  const off = asked === 'off' || params.get('dictate') === 'off'
  return {
    transcriber: off ? 'off' : server ? 'server' : touch ? 'device' : 'off',
    choices: touch ? ['off', 'device', 'server'] : ['off', 'server'],
    address: server && asked !== 'noaddress' ? VOICE_ADDRESS : '',
    model: '',
    hasKey: server && !KEYLESS_VOICES.includes(asked),
    refused: asked === 'refused'
  }
}

function previewSpeech(params) {
  const asked = params.get('speech')
  const server = SERVER_VOICES.includes(asked)
  return {
    voice: server ? 'server' : asked === 'device' ? 'device' : 'off',
    choices: ['off', 'device', 'server'],
    address: server && asked !== 'noaddress' ? SPEECH_ADDRESS : '',
    model: '',
    name: '',
    hasKey: server && !KEYLESS_VOICES.includes(asked),
    refused: asked === 'refused'
  }
}

function answerOf(kind, language) {
  if (kind === 'long') {
    return `${LONG_SENTENCE[language]} `.repeat(30)
  }
  return (ANSWERS[kind] || ANSWERS.text)[language]
}

function spokenMilliseconds(text) {
  return text.length * SPOKEN_MS_PER_CHARACTER
}

function parsedAddress(text) {
  try {
    return new URL(text.trim())
  } catch (err) {
    console.error(err)
    return null
  }
}

function voiceAddressOf(text) {
  const address = parsedAddress(text)
  if (!address) {
    return null
  }
  const plain = address.protocol === 'https:' && !address.username && !address.password && !address.search && !address.hash
  return plain && text.length <= MOST_ADDRESS ? address : null
}

function linkSessions() {
  return [
    { name: 'project-api', label: 'project-api', tabs: [tab('project-api', 'claude', 1, 4), tab('project-api', 'bash', 2, 300)] },
    { name: 'project-web', label: 'project-web', tabs: [tab('project-web', 'bash', 1, 900)] },
    { name: 'project-docs', label: 'project-docs', tabs: [tab('project-docs', 'claude', 1, 600)] }
  ]
}

function tmuxSessions() {
  return [
    { name: 'api', label: 'api', tabs: [tab('api', 'claude', 1, 4, '/home/dev', false), tab('api', 'bash', 2, 300, '/home/dev', false)] },
    { name: 'docs', label: 'docs', tabs: [tab('docs', 'bash', 1, 900, '/home/dev', false)] }
  ]
}

export const ESC = '\x1b'
const SEQUENCE = /^(?:\[[0-?]*[ -/]*[@-~]|O.|\x7f)/

export function keysOf(text) {
  return text.split(ESC).flatMap((part, index) => {
    if (index === 0) {
      return [...part]
    }
    const sequence = SEQUENCE.exec(part)
    return sequence ? [...part.slice(sequence[0].length)] : [ESC, ...part]
  })
}

const CLEAR_SCREEN = '\x1b[H\x1b[2J\x1b[3J'

function chunks(text, width) {
  const characters = Array.from(text)
  const rows = []
  do {
    rows.push(characters.splice(0, width).join(''))
  } while (characters.length)
  return rows
}

const CLAUDE_BANNER = '\x1b[38;5;208m✻\x1b[0m Welcome to Claude Code (preview data, no machine is contacted)'

function claudeScreen({ cols, sent, input }) {
  const rule = `\x1b[38;5;244m${'─'.repeat(cols)}\x1b[0m`
  const rows = chunks(input, cols - 3)
  const typed = rows.map((row, index) => `${index ? '  ' : '❯ '}${row}`)
  const column = 2 + Array.from(rows.at(-1)).length
  const lines = [CLAUDE_BANNER, '', ...sent.map((text) => `> ${text}`), rule, ...typed, rule]
  return `${lines.join('\r\n')}\r\n  ? for shortcuts\x1b[2A\r\x1b[${column}C`
}

function opencodeScreen({ cols, sent, input }) {
  const rows = chunks(input, cols - 10)
  const column = 5 + Array.from(rows.at(-1)).length
  const lines = [
    '\x1b[1mopencode\x1b[0m (preview data, no machine is contacted)',
    '',
    ...sent.map((text) => `  > ${text}`),
    '  ┃',
    ...rows.map((row) => `  ┃  ${row}`),
    '  ┃',
    '  ┃  Build · preview model'
  ]
  return `${lines.join('\r\n')}\r\n  ╹${'▀'.repeat(Math.max(3, cols - 5))}\x1b[3A\r\x1b[${column}C`
}

const ANSWER_INDENT = 7

function questionScreen({ cols, input }) {
  const rows = chunks(input || 'Type something else', cols - ANSWER_INDENT - 1)
  const answer = rows.map((row, index) => `${index ? '       ' : '  \u276f 3. '}${row}`)
  const column = ANSWER_INDENT + (input ? Array.from(rows.at(-1)).length : 0)
  const lines = [CLAUDE_BANNER, '', '\u2500'.repeat(cols), '  Which one should I take?', '', '    1. The first', '    2. The second', ...answer, '', '  enter to submit \u00b7 esc to cancel']
  return `${lines.join('\r\n')}\x1b[2A\r\x1b[${column}C`
}

const AGENT_SCREENS = { claude: claudeScreen, opencode: opencodeScreen }

function typeInto(prompt, text) {
  for (const character of keysOf(text)) {
    if (character === '\r') {
      if (prompt.input.trim()) {
        prompt.sent.push(prompt.input.trim())
      }
      prompt.input = ''
    } else if (character === '\x7f') {
      prompt.input = Array.from(prompt.input).slice(0, -1).join('')
    } else if (character >= ' ') {
      prompt.input += character
    }
  }
}

const MENU = ['\u2500'.repeat(30), ' Do you want to proceed?', ' \u276f 1. Yes', '   2. No', '', ' esc to cancel']
const LEAVES_MENU = [ESC, '1', '2', '\r']

function createProgram(tmuxName, cols, dialog) {
  const kind = tmuxName.split('_')[2]
  const question = dialog === 'question'
  let asking = dialog !== null && kind === 'claude'
  const asked = (prompt) => (question ? questionScreen(prompt) : MENU.join('\r\n'))
  const draw = AGENT_SCREENS[kind] && ((prompt) => (asking ? asked(prompt) : AGENT_SCREENS[kind](prompt)))
  const prompt = { cols, sent: [], input: '' }
  const decoder = new TextDecoder()
  return {
    submitted: () => prompt.sent.length,
    banner: () => (draw ? draw(prompt) : 'dev@preview:~/workspace$ '),
    echo(bytes) {
      if (!draw) {
        return Array.from(bytes, (byte) => (byte === 13 ? '\r\n> ' : byte === 127 ? '\b \b' : String.fromCharCode(byte))).join('')
      }
      const text = decoder.decode(bytes, { stream: true })
      if (asking && !question) {
        asking = !LEAVES_MENU.includes(text)
      } else {
        typeInto(prompt, text)
      }
      return CLEAR_SCREEN + draw(prompt)
    },
    resize(next) {
      prompt.cols = next
      return draw ? CLEAR_SCREEN + draw(prompt) : ''
    }
  }
}

function previewTheme(params) {
  const theme = THEME_NAMES.includes(params.get('theme')) ? params.get('theme') : DEFAULT_THEME
  if (!params.has('custom')) {
    return { theme }
  }
  const customTheme = customOf(shippedAppearance(params.get('custom')))
  if (params.has('typo')) {
    customTheme.ui.accent = params.get('typo')
  }
  return { theme, customTheme }
}

function copyOf(custom) {
  return { base: custom.base, ui: { ...custom.ui }, terminal: { ...custom.terminal } }
}

export function createMockBackend(search, world = {}) {
  const params = new URLSearchParams(search)
  const key = {
    state: params.get('key') || 'ready',
    publicKey: PUBLIC_KEY,
    needsPassphrase: params.get('storage') === 'passphrase',
    storage: params.get('storage') || 'keyring'
  }
  const phone = params.get('phone') || ''
  const system = params.get('system') || (phone ? 'android' : 'desktop')
  const approval = params.get('approve') || ''
  const approves = !['off', 'weak'].includes(approval)
  const moves = params.get('move') || ''
  let moveFailed = false
  let pickedLive = false
  const pickEncrypted = params.get('pick') === 'locked'
  const settings = { ...DEFAULT_SETTINGS, language: params.get('lang') || DEFAULT_SETTINGS.language, ...previewTheme(params), ...world.settings }
  const canImport = system !== 'ios' && params.get('import') !== 'off' && phone !== 'nolock'
  const ownKey = params.get('keys') === 'own' ? 'id_work' : ''
  const machines =
    world.machines ??
    (params.has('empty')
      ? []
      : [
          machine('m1', 'Dev server', 'dev.example.test', 'dev'),
          machine('m2', 'Staging', 'staging.example.test', 'deploy'),
          machine('m3', 'Laptop', 'laptop.example.test', 'me')
        ])
  const sessions = world.sessions ?? {
    m1: [
      { name: 'api', label: 'api', tabs: [inState('working', '', 1000, tab('api', 'claude', 1, 4)), tab('api', 'bash', 2, 300)] },
      { name: 'web-front', label: 'web-front', tabs: [inState('waiting', 'permission', 1001, tab('web-front', 'opencode', 1, 900))] }
    ],
    m2: [],
    m3: null
  }
  const keepsPasswords = params.get('passwords') !== 'memory' && phone !== 'nolock' && key.storage !== 'passphrase'
  const keptPasswords = new Set()
  const refusedPasswords = new Set()
  let refusesLater = params.get('password') === 'refused'
  let nextMachine = 10
  const latency = Number(params.get('latency') || 0)
  const tested = new Map()
  const reads = new Map()
  const notices = noticed(params)

  if (params.has('states') && machines.length) {
    everyState(machines, sessions)
  }

  if (params.has('now') && machines.length) {
    const [name, kind] = params.get('now').split(':')
    sessions.m1[0].tabs[0] = inState(name, kind, 1001, sessions.m1[0].tabs[0])
  }

  if (params.has('agents') && machines.length) {
    sessions.m1.unshift(otherAgents())
  }
  if (params.has('pulse') && machines.length) {
    const [working, waiting] = params.get('pulse').split(',').map(Number)
    sessions.m1 = [...only('working', working || 0), ...only('waiting', waiting || 0)]
  }

  if (params.has('tabs') && machines.length) {
    sessions.m1[0].tabs = Array.from({ length: Number(params.get('tabs')) || 1 }, (_, index) => tab(sessions.m1[0].name, index % 2 ? 'bash' : 'claude', index + 1, 60))
  }

  if (params.has('refused')) {
    machines.push(machine('m4', 'Storage', 'refused.example.test', 'me'))
    sessions.m4 = []
  }

  if (params.has('notmux')) {
    machines.push(machine('m6', 'Bare', 'notmux.example.test', 'me'))
    sessions.m6 = []
  }

  if (params.has('engine')) {
    machines.push(machine('m7', 'Build', 'engine.example.test', 'me'))
    sessions.m7 = tmuxSessions()
  }

  if (params.has('lost')) {
    machines.push(machine('m11', 'Archive', 'lost.example.test', 'me'))
    sessions.m11 = linkSessions()
  }

  if (params.has('busy')) {
    machines.push(machine('m12', 'Render', 'busy.example.test', 'me'))
    sessions.m12 = linkSessions()
  }

  const listed = new Map()
  const dropped = new Set()

  function startAsking(machineId, tmuxName) {
    const found = (sessions[machineId] || []).flatMap((session) => session.tabs).find((item) => item.tmuxName === tmuxName)
    if (found) {
      found.state = { name: 'waiting', kind: 'question', since: ASKING_SINCE }
    }
  }

  function isBack(host) {
    return params.get('lost') === 'back' && listed.get(host) > LOST_LISTINGS
  }

  function linkState(host) {
    const before = listed.get(host) || 0
    listed.set(host, before + 1)
    if (before === 0) {
      return null
    }
    if (host.startsWith('busy')) {
      return 'machine_busy'
    }
    return host.startsWith('lost') && !isBack(host) ? 'timeout' : null
  }

  if (params.has('password')) {
    machines.push({ ...machine('m13', 'Atelier', 'atelier.example.test', 'camille'), signIn: 'password' })
    sessions.m13 = linkSessions()
    if (keepsPasswords) {
      keptPasswords.add('m13')
    }
  }

  if (params.has('windows')) {
    machines.push(machine('m5', 'Desk', 'windows.example.test', 'me'))
    sessions.m5 = []
  }

  let endDictation = () => {}
  let endListening = () => {}
  let voice = world.voice ?? previewVoice(params)

  function changed(change) {
    voice = { ...voice, ...change }
    return { ...voice }
  }

  function voiceRefusal() {
    if (voice.refused) {
      return 'voice_key_refused'
    }
    return voice.hasKey ? null : 'voice_key_missing'
  }

  function held() {
    return new Promise((resolve) => (endDictation = resolve))
  }

  function endsByItself({ silence, longest }) {
    const said = PARTIALS.en.length * PARTIAL_EVERY_MS
    const timer = setTimeout(() => endDictation(true), Math.min(said + silence * 1000, longest * 1000))
    const end = endDictation
    endDictation = (kept) => {
      clearTimeout(timer)
      end(kept)
    }
  }

  async function serverDictation(spoken, { recording, ending }, limits) {
    const refusal = voiceRefusal()
    if (refusal) {
      return fail(refusal)
    }
    await wait()
    endDictation(false)
    const stopped = held()
    endsByItself(limits)
    recording()
    if (!(await stopped)) {
      return null
    }
    ending()
    const replied = new Promise((resolve) => {
      const timer = setTimeout(() => resolve(true), TRANSCRIBED_AFTER_MS)
      endDictation = (kept) => {
        if (!kept) {
          clearTimeout(timer)
          resolve(false)
        }
      }
    })
    if (!(await replied)) {
      return null
    }
    if (params.get('voice') === 'unreachable') {
      return fail('voice_unreachable')
    }
    if (params.get('say') === 'nothing') {
      return ''
    }
    return params.get('say') === 'annule' ? `${spoken} annule` : spoken
  }
  function listeningRefusal() {
    if (voice.transcriber === 'off') {
      return 'dictation_unavailable'
    }
    return voice.transcriber === 'server' ? voiceRefusal() : null
  }

  let read = ''
  let itself = ''

  function outputNow() {
    return { ...(OUTPUTS[params.get('output')] ?? NO_OUTPUT) }
  }

  function speakFreely(language, { transcribing = () => {}, partial = () => {}, sentence = () => {}, failed = () => {} }, giveUp, silence = DEFAULT_LIMITS.free) {
    const server = voice.transcriber === 'server'
    const spoken = DICTATED[language] || DICTATED.en
    const said = itself || (params.get('say') === 'annule' ? `${spoken} annule` : spoken)
    itself = ''
    let timer = null
    let hushed = () => {}

    function listen() {
      hushed = speak(language, server ? () => {} : partial, server ? transcribe : tell, silence)
    }

    function transcribe() {
      transcribing(true)
      timer = setTimeout(() => {
        transcribing(false)
        tell()
      }, TRANSCRIBED_AFTER_MS)
    }

    function tell() {
      if (server && params.get('voice') === 'unreachable') {
        failed('voice_unreachable')
      } else if (!(server && params.get('say') === 'nothing')) {
        sentence(said)
      }
      if (params.get('free') === 'again') {
        listen()
      }
    }

    if (params.get('free') === 'failed') {
      failed('dictation_failed')
      timer = setTimeout(giveUp, FREE_RETRY_MS)
    } else if (params.get('free') !== 'never') {
      listen()
    }
    return () => {
      hushed()
      clearTimeout(timer)
    }
  }

  function watchFreely(language, events, { watch, silence, ended, end }) {
    const asked = params.get('interrupt')
    let quieten = () => {}
    const timer = setTimeout(() => {
      if (!(asked in HEARD_MS)) {
        return
      }
      events.watched?.(HEARD_MS[asked])
      if (asked === 'short') {
        return
      }
      itself = asked === 'echo' ? read : ''
      events.interrupted?.()
      if (watch === 'reading' && voice.transcriber === 'server') {
        quieten = speakFreely(language, events, () => end(fail('dictation_failed')), silence)
      } else {
        end()
      }
    }, HEARD_AFTER_MS)
    events.watched?.(0)
    return {
      hush: () => {
        clearTimeout(timer)
        quieten()
      },
      ended
    }
  }

  const away = params.get('away')
  const attached = new Set()
  let openingHangs = false

  function loseSilent(machineId) {
    for (const link of attached) {
      if (link.silent && (!machineId || link.machineId === machineId)) {
        attached.delete(link)
        link.handlers.onExit({ lost: true })
      }
    }
  }

  if (away) {
    globalThis.document?.addEventListener('visibilitychange', () => {
      if (globalThis.document.visibilityState === 'hidden') {
        attached.forEach((link) => (link.silent = true))
      } else if (away === 'cut' || away === 'hang') {
        openingHangs = away === 'hang'
        loseSilent()
      }
    })
  }

  function wait() {
    return latency ? new Promise((resolve) => setTimeout(resolve, latency)) : Promise.resolve()
  }

  function refusesKey(host) {
    return host.startsWith('refused') && (tested.get(host) || 0) < 2
  }

  const engines = new Set(world.engines ?? (params.has('windows') ? ['windows.example.test'] : []))
  const staleWindows = new Set(params.has('windows') && params.has('outdated') ? ['windows.example.test'] : [])
  const unsharedWindows = new Set(params.has('windows') && params.has('unshared') ? ['windows.example.test'] : [])

  function isWindows(host) {
    return host.startsWith('windows')
  }

  function carriesEngineFor(host) {
    return isWindows(host) && !host.startsWith('windows-bare')
  }

  const HOOK_FILES = { claude: '~/.claude/skills/drover/.claude-plugin/plugin.json', copilot: '~/.copilot/hooks/drover.json', grok: '~/.grok/hooks/drover.json' }
  const HOOK_STANDINGS = { claude: params.has('reply') ? 'installed' : 'absent', copilot: 'installed', grok: 'absent' }
  const HOOKS = Object.keys(HOOK_FILES).map((agent) => ({ agent, standing: HOOK_STANDINGS[agent], file: HOOK_FILES[agent] }))
  let hooksEngine = ['outdated', 'absent'].includes(params.get('hooks')) ? params.get('hooks') : 'ready'

  let olderEngine = params.get('hooks') === 'older'
  let behindEngine = params.get('hooks') === 'behind'

  function hooksOf(refused) {
    const ready = hooksEngine === 'ready'
    const known = HOOKS.filter((hook) => !(olderEngine && hook.agent === 'claude'))
    return { engine: hooksEngine, refused: ready ? refused : null, hooks: ready ? known.map((hook) => ({ ...hook })) : [], replies: ready && !olderEngine, behind: ready && (olderEngine || behindEngine) }
  }

  let speech = previewSpeech(params)
  let endSpeaking = () => {}
  let turns = FIRST_TURN
  let takes = 0

  function voiceFor(milliseconds) {
    endSpeaking()
    return new Promise((resolve) => {
      const timer = setTimeout(() => resolve('ended'), milliseconds)
      endSpeaking = () => {
        clearTimeout(timer)
        resolve('stopped')
      }
    })
  }

  function spoken(change) {
    speech = { ...speech, ...change }
    return { ...speech }
  }

  function speechRefusal() {
    if (speech.refused) {
      return 'voice_key_refused'
    }
    if (!speech.address) {
      return 'voice_address'
    }
    if (!speech.hasKey) {
      return 'voice_key_missing'
    }
    return params.get('speech') === 'unreachable' ? 'voice_unreachable' : null
  }

  const answering = new Set()

  function replyRefusal() {
    const asked = params.get('reply')
    return ['engine', 'tmux', 'restart'].includes(asked) ? `reply_${asked}` : null
  }

  function takenReply() {
    const asked = params.get('reply')
    takes += 1
    if (asked === 'none' || (asked === 'late' && takes === 1)) {
      return null
    }
    return answerOf(asked, settings.language === 'fr' ? 'fr' : 'en')
  }

  function takeTurn(machineId, tmuxName, report) {
    const found = (sessions[machineId] || []).flatMap((session) => session.tabs).find((item) => item.tmuxName === tmuxName)
    if (!found) {
      return
    }
    const become = (name) => {
      turns += 1
      found.state = { name, kind: null, since: turns }
      report()
    }
    answering.add(tmuxName)
    become('working')
    setTimeout(() => {
      answering.delete(tmuxName)
      become('done')
    }, TURN_MS)
  }

  function lacksTmux(host) {
    return host.startsWith('notmux-arm')
  }

  function engineState(host) {
    if (engines.has(host)) {
      return null
    }
    if (world.engines) {
      return isOutdated(host) ? null : 'engine_required'
    }
    if (host === '') {
      return ['engine', 'outdated'].includes(params.get('local')) ? 'engine_required' : null
    }
    if (host === 'engine.example.test') {
      return params.get('engine')
    }
    return carriesEngineFor(host) || (host.startsWith('notmux') && !lacksTmux(host)) ? 'engine_required' : null
  }

  function isOutdated(host) {
    if (host === '') {
      return params.get('local') === 'outdated' && !engines.has(host)
    }
    if (isWindows(host)) {
      return staleWindows.has(host)
    }
    return host.startsWith('staging') && (params.has('states') || params.has('outdated')) && !engines.has(host)
  }

  function stateOf(machineId) {
    return engineState(machines.find((item) => item.id === machineId)?.host || '')
  }

  function hidesSessions(machineId) {
    const code = stateOf(machineId)
    return code && !['engine_required', 'engine_unusable'].includes(code) ? code : null
  }

  const storedKeys = ownKey ? [{ name: ownKey, publicKey: IMPORTED_KEY, installCommand: installLine(IMPORTED_KEY) }] : []
  machines.forEach((listed) => {
    listed.key = listed.signIn === 'password' ? '' : ownKey
  })

  function installLine(publicKey) {
    return `printf '\\n%s\\n' '${publicKey}' >> ~/.ssh/authorized_keys && echo "Drover: key added for $(id -un)"`
  }

  function readKeyFile(path, filePassphrase) {
    if (path.includes('missing') || (path === PICKED_PATH && !pickedLive)) {
      return 'key_file_unreadable'
    }
    if (path.endsWith('.pub')) {
      return 'key_file_unsupported'
    }
    const encrypted = path === PICKED_PATH ? pickEncrypted : CANDIDATES.some((candidate) => candidate.path === path && candidate.encrypted)
    if (encrypted && !filePassphrase) {
      return 'key_file_locked'
    }
    return encrypted && filePassphrase !== FILE_PASSPHRASE ? 'bad_passphrase' : null
  }

  const KEY_REFUSALS = { missing: 'key_missing', locked: 'key_locked', unreadable: 'key_store', down: 'key_store' }

  function lacksDeviceKey(host, ownKey) {
    return host !== '' && !ownKey && KEY_REFUSALS[key.state]
  }

  const PASSWORD_HOSTS = { refused: 'password_refused', code: 'password_second_step', keyonly: 'password_unavailable', expired: 'password_expired' }

  function passwordHostRefusal(host) {
    return Object.entries(PASSWORD_HOSTS).find(([start]) => host.startsWith(start))?.[1] ?? null
  }

  function reachedAsBefore(machineId, { host, port, user }) {
    const saved = machines.find((item) => item.id === machineId)
    return keptPasswords.has(machineId) && saved.host === host && saved.port === port && saved.user === user
  }

  function passwordRefusalOf(machine) {
    if (refusedPasswords.has(machine.id)) {
      return 'password_refused'
    }
    return keptPasswords.has(machine.id) ? passwordHostRefusal(machine.host) : 'password_needed'
  }

  function keepPassword(machineId, password) {
    if (password) {
      keptPasswords.add(machineId)
      refusedPasswords.delete(machineId)
    }
  }

  function signInRefusal(machine) {
    if (machine?.signIn === 'password') {
      return passwordRefusalOf(machine)
    }
    const host = machine?.host || ''
    return lacksDeviceKey(host, machine?.key) || (refusesKey(host) ? 'auth_failed' : null)
  }

  function status() {
    const publicKey = key.state === 'ready' ? key.publicKey : null
    return {
      state: key.state,
      publicKey,
      installCommand: publicKey && installLine(publicKey),
      canImport,
      needsPassphrase: key.needsPassphrase,
      storage: key.storage,
      deviceLock: phone === 'lock' && !key.needsPassphrase,
      movesToDeviceLock: phone === 'lock' && key.needsPassphrase && !moveFailed,
      moveFailed,
      keepsPasswords,
      system
    }
  }

  return {
    openLink: async (address) => {
      globalThis.open?.(address, '_blank', 'noopener')
    },
    async clipboardRead() {
      if (params.get('clipboard') === 'refused') {
        return fail('clipboard_refused')
      }
      return params.get('clipboard') === 'empty' ? '' : CLIPBOARD
    },
    keyStatus: async () => (key.state === 'down' ? fail('key_store') : status()),
    async keyCreate(passphrase, replaceUnreadable) {
      if (key.state !== 'missing' && !(replaceUnreadable && key.state === 'unreadable')) {
        return fail('key_exists')
      }
      if (key.needsPassphrase && (passphrase || '').length < 8) {
        return fail('passphrase_too_short')
      }
      key.state = 'ready'
      return status()
    },
    async keyUnlock(passphrase) {
      if (status().deviceLock && !approves) {
        return fail(approval === 'weak' ? 'key_needs_code' : 'key_locked')
      }
      if (!status().deviceLock && passphrase !== 'preview-passphrase') {
        return fail('bad_passphrase')
      }
      moveFailed = status().movesToDeviceLock && moves === 'fail'
      if (status().movesToDeviceLock) {
        key.needsPassphrase = false
        key.storage = 'keyring'
      }
      key.state = 'ready'
      return status()
    },
    async keyPick() {
      pickedLive = true
      return { path: PICKED_PATH, name: 'id_atelier', encrypted: pickEncrypted, algorithm: 'ssh-ed25519', fingerprint: FINGERPRINT }
    },
    async keyPickDrop() {
      pickedLive = false
    },
    keyCandidates: async () => CANDIDATES.map((candidate) => ({ ...candidate })),
    async keyImport({ path, filePassphrase, passphrase, replace }) {
      if (key.state !== 'missing' && !replace) {
        return fail('key_exists')
      }
      const refusal = readKeyFile(path, filePassphrase)
      if (refusal) {
        return fail(refusal)
      }
      if (key.needsPassphrase && (passphrase || '').length < 8) {
        return fail('passphrase_too_short')
      }
      pickedLive &&= path !== PICKED_PATH
      key.state = 'ready'
      key.publicKey = IMPORTED_KEY
      return status()
    },
    keyList: async () => storedKeys.map((stored) => ({ ...stored })),
    async keyAdd({ path, filePassphrase }) {
      const refusal = readKeyFile(path, filePassphrase)
      if (refusal) {
        return fail(refusal)
      }
      const name = path.split(/[\\/]/).pop()
      let stored = storedKeys.find((item) => item.name === name)
      if (!stored) {
        stored = { name, publicKey: IMPORTED_KEY, installCommand: installLine(IMPORTED_KEY) }
        storedKeys.push(stored)
      }
      pickedLive &&= path !== PICKED_PATH
      return { ...stored }
    },
    async keyPreview({ path, filePassphrase }) {
      const refusal = readKeyFile(path, filePassphrase)
      return refusal ? fail(refusal) : { name: '', publicKey: IMPORTED_KEY, installCommand: installLine(IMPORTED_KEY) }
    },
    async keyRelease(name) {
      const index = storedKeys.findIndex((stored) => stored.name === name)
      if (index >= 0 && !machines.some((machine) => machine.key === name)) {
        storedKeys.splice(index, 1)
      }
    },
    async machineTest({ host, port, user, file, key: ownKey, signIn, password, machineId }) {
      await wait()
      const refusal = file && readKeyFile(file.path, file.filePassphrase)
      if (refusal) {
        return fail(refusal)
      }
      const byPassword = signIn === 'password'
      if (byPassword && !password && !reachedAsBefore(machineId, { host, port, user })) {
        return fail('password_needed')
      }
      if (!byPassword && lacksDeviceKey(host, file || ownKey)) {
        return fail(lacksDeviceKey(host, file || ownKey))
      }
      tested.set(host, (tested.get(host) || 0) + 1)
      if (host.startsWith('down')) {
        return fail('unreachable')
      }
      if (byPassword && passwordHostRefusal(host)) {
        return fail(passwordHostRefusal(host))
      }
      if (!byPassword && isWindows(host) && tested.get(host) < 2) {
        return fail('auth_failed')
      }
      if (isWindows(host) && !carriesEngineFor(host)) {
        return fail('windows_machine')
      }
      if (lacksTmux(host)) {
        return fail('tmux_missing')
      }
      if (engineState(host) === 'engine_required') {
        return fail('engine_required')
      }
      return !byPassword && refusesKey(host) ? fail('auth_failed') : undefined
    },
    async machineUpdate(machineId, { hostKey, password, ...change }) {
      const machine = machines.find((item) => item.id === machineId)
      const moved = change.host !== machine.host || change.port !== machine.port
      if (moved && !hostKey) {
        return fail('host_key_unknown')
      }
      if (change.signIn === 'password' && !password && !reachedAsBefore(machineId, change)) {
        return fail('password_needed')
      }
      if (change.signIn !== 'password') {
        keptPasswords.delete(machineId)
        refusedPasswords.delete(machineId)
      }
      keepPassword(machineId, password)
      Object.assign(machine, change, hostKey ? { hostKey, hostKeyFingerprint: FINGERPRINT } : {})
      return { ...machine }
    },
    machineReconnect: () => wait(),
    async machineCheck(machineId) {
      await wait()
      loseSilent(machineId)
    },
    settingsGet: async () => ({ ...settings }),
    async settingsLanguage(language) {
      if (!LANGUAGES.includes(language)) {
        return fail('invalid_input')
      }
      settings.language = language
      return { ...settings }
    },
    themeGet: async () => appearanceOf(settings),
    async themeChoose(name) {
      if (!THEME_NAMES.includes(name)) {
        return fail('invalid_input')
      }
      if (name === CUSTOM && !settings.customTheme) {
        settings.customTheme = customOf(appearanceOf(settings))
      }
      settings.theme = name
      return appearanceOf(settings)
    },
    async themeCustomize(custom) {
      const problem = customProblem(custom)
      if (problem) {
        return fail('invalid_input', problem)
      }
      settings.customTheme = copyOf(custom)
      settings.theme = CUSTOM
      return appearanceOf(settings)
    },
    machinesList: async () => machines.map((machine) => ({ ...machine })),
    async machineProbe(host) {
      await wait()
      if (host.startsWith('down')) {
        return fail('unreachable')
      }
      return { algorithm: 'ssh-ed25519', fingerprint: FINGERPRINT, publicKey: HOST_KEY, checkCommand: isWindows(host) ? WINDOWS_CHECK_COMMAND : CHECK_COMMAND, windows: isWindows(host), windowsEngine: carriesEngineFor(host) }
    },
    localAvailable: async () => params.get('local') !== 'off' && !machines.some((machine) => machine.local),
    async machineAddLocal(label) {
      const added = { id: `m${nextMachine}`, label, host: '', port: 0, user: '', hostKey: '', hostKeyFingerprint: '', local: true }
      nextMachine += 1
      machines.push(added)
      sessions[added.id] = []
      return { ...added }
    },
    async machineAdd({ password, ...form }) {
      const added = { ...form, id: `m${nextMachine}`, hostKeyFingerprint: FINGERPRINT, local: false }
      nextMachine += 1
      keepPassword(added.id, password)
      machines.push(added)
      sessions[added.id] = []
      return { ...added }
    },
    async machineRemove(machineId) {
      const index = machines.findIndex((machine) => machine.id === machineId)
      if (index >= 0) {
        machines.splice(index, 1)
      }
      keptPasswords.delete(machineId)
      refusedPasswords.delete(machineId)
    },
    async machineTrustHostKey(machineId) {
      sessions[machineId] = sessions[machineId] || []
      return { ...machines.find((machine) => machine.id === machineId) }
    },
    imageUpload: async () => '/home/dev/.cache/drover/images/paste-preview.png',
    voiceGet: async () => ({ ...voice }),
    async voiceChoose(transcriber) {
      return voice.choices.includes(transcriber) ? changed({ transcriber }) : fail('invalid_input')
    },
    async voiceAddress({ address: text, model }) {
      const address = voiceAddressOf(text)
      if (!address) {
        return fail('voice_address')
      }
      const moved = !voice.address || new URL(voice.address).origin !== address.origin
      return changed({ address: address.href.replace(/\/$/, ''), model, hasKey: voice.hasKey && !moved })
    },
    async voiceKey(key, address) {
      if (key === null) {
        return changed({ hasKey: false })
      }
      if (!voice.address || voiceAddressOf(address)?.href.replace(/\/$/, '') !== voice.address) {
        return fail('voice_address')
      }
      return VISIBLE_KEY.test(key) ? changed({ hasKey: true, refused: false }) : fail('invalid_input')
    },
    async voiceTest() {
      await wait()
      const refusal = voiceRefusal() ?? (params.get('voice') === 'paused' ? 'voice_paused' : null)
      if (refusal) {
        return fail(refusal)
      }
      return params.get('voice') === 'unreachable' ? fail('voice_unreachable') : { ...voice }
    },
    speechGet: async () => ({ ...speech }),
    async speechChoose(voice) {
      return speech.choices.includes(voice) ? spoken({ voice }) : fail('invalid_input')
    },
    async speechAddress({ address: text, model, name }) {
      const address = voiceAddressOf(text)
      if (!address) {
        return fail('voice_address')
      }
      const moved = !speech.address || new URL(speech.address).origin !== address.origin
      return spoken({ address: address.href.replace(/\/$/, ''), model, name, hasKey: speech.hasKey && !moved })
    },
    async speechKey(key, address) {
      if (key === null) {
        return spoken({ hasKey: false })
      }
      if (!speech.address || voiceAddressOf(address)?.href.replace(/\/$/, '') !== speech.address) {
        return fail('voice_address')
      }
      return VISIBLE_KEY.test(key) ? spoken({ hasKey: true, refused: false }) : fail('invalid_input')
    },
    async speechTest() {
      await wait()
      const refusal = speechRefusal() ?? (params.get('speech') === 'paused' ? 'voice_paused' : null)
      return refusal ? fail(refusal) : { ...speech }
    },
    async speechFetch(text) {
      read = text
      await wait()
      const refusal = speechRefusal()
      return refusal ? fail(refusal) : silentWave(spokenMilliseconds(text))
    },
    speechCancel: async () => {},
    async speechSpeak(text) {
      read = text
      await voiceFor(spokenMilliseconds(text))
    },
    speechHush: async () => endSpeaking(),
    speechPlayable: () => voice.choices.includes('device'),
    speechPlay: (sound) => voiceFor(waveMilliseconds(sound)),
    speechDevice: async () => params.get('voices') !== 'none',
    voiceOutput: async () => outputNow(),
    async tabReply(machineId, tmuxName, action) {
      const refusal = action !== 'off' && replyRefusal()
      if (refusal) {
        return fail(refusal)
      }
      return action === 'take' && !answering.has(tmuxName) ? takenReply() : null
    },
    watchMinimised: () => () => {},
    async dictate(language, { recording = () => {}, dropped = () => {}, partial = () => {}, ending = () => {} } = {}, limits = DEFAULT_LIMITS) {
      const outcome = params.get('dictate')
      const spoken = DICTATED[language] || DICTATED.en
      if (voice.transcriber === 'server' && !outcome) {
        return serverDictation(spoken, { recording, ending }, limits)
      }
      if (outcome === 'left') {
        await wait()
        dropped()
        return null
      }
      if (!outcome) {
        await wait()
        endDictation(true)
        let hushed = () => {}
        const ended = new Promise((resolve) => {
          endDictation = (kept) => {
            hushed()
            resolve(kept ? spoken : null)
          }
        })
        endsByItself(limits)
        recording()
        hushed = speak(language, partial)
        return ended
      }
      const held = globalThis.document?.activeElement
      await wait()
      held?.focus?.()
      if (outcome === 'denied') {
        return fail('dictation_denied')
      }
      if (outcome === 'unavailable') {
        return fail('dictation_unavailable')
      }
      if (outcome === 'fail') {
        return fail('dictation_failed')
      }
      if (outcome === 'nothing') {
        return fail('dictation_nothing')
      }
      if (outcome === 'cancel') {
        await new Promise((resolve) => setTimeout(resolve, SHEET_CLOSED_MS))
      }
      return outcome === 'cancel' || outcome === 'closed' ? null : spoken
    },
    dictationStop: async () => endDictation(true),
    dictationCancel: async () => endDictation(false),
    async listenFreely(language, events = {}, { watch, silence } = {}) {
      endListening()
      let stopped = false
      let hush = () => {}
      let settle = () => {}
      const ended = new Promise((resolve) => (settle = resolve))
      const end = (outcome = 'stopped') => {
        stopped = true
        hush()
        settle(outcome)
      }
      endListening = end
      const refusal = watch && voice.transcriber !== 'off' ? null : listeningRefusal()
      if (refusal) {
        return fail(refusal)
      }
      await wait()
      if (stopped) {
        return ended
      }
      if (watch && (params.get('interrupt') === 'refused' || outputNow().kind === 'unknown')) {
        return fail('microphone_unavailable')
      }
      if (params.get('free') === 'denied') {
        return fail('dictation_denied')
      }
      events.ready?.()
      if (watch) {
        const watching = watchFreely(language, events, { watch, silence, ended, end })
        hush = watching.hush
        return watching.ended
      }
      if (params.get('free') === 'microphone') {
        return fail('microphone_unavailable')
      }
      if (!stopped) {
        hush = speakFreely(language, events, () => end(fail('dictation_failed')), silence)
      }
      return ended
    },
    listenFreelyStop: async () => endListening(),
    listenFreelyHush: async () => {},
    windowFullscreen: async () => {},
    async engineInstall(machineId) {
      await wait()
      const host = machines.find((item) => item.id === machineId)?.host || ''
      if (host.startsWith('notmux-arm')) {
        return fail('engine_unsupported')
      }
      if (params.get('install') === 'fail') {
        return fail('engine_install_failed')
      }
      engines.add(host)
      staleWindows.delete(host)
      unsharedWindows.delete(host)
    },
    async engineUpdate() {
      await wait()
      hooksEngine = 'ready'
      olderEngine = false
      behindEngine = false
    },
    async hooksList() {
      await wait()
      return hooksOf(null)
    },
    async hookSet(machineId, agent, installed) {
      await wait()
      const hook = HOOKS.find((item) => item.agent === agent)
      const refused = installed && hook.standing !== 'absent' ? 'hook_taken' : null
      if (!refused) {
        hook.standing = installed ? 'installed' : 'absent'
      }
      return hooksOf(refused)
    },
    async sessionsList(machineId) {
      const listed = machines.find((item) => item.id === machineId)
      const host = listed?.host || ''
      if (signInRefusal(listed)) {
        return fail(signInRefusal(listed))
      }
      if (lacksTmux(host)) {
        return fail('tmux_missing')
      }
      if (host.startsWith('slow')) {
        return new Promise(() => {})
      }
      const link = linkState(host)
      if (link) {
        await wait()
        return fail(link)
      }
      if (sessions[machineId] === null) {
        return fail('host_key_changed', 'the host key of the machine has changed (now SHA256:OtherOtherOtherOther)')
      }
      const code = engineState(host)
      reads.set(machineId, (reads.get(machineId) || 0) + 1)
      const read = params.has('finish') && reads.get(machineId) > 1 ? finished : (item) => ({ ...item })
      return {
        sessions: (sessions[machineId] || []).map((session) => withNotices(notices, reads.get(machineId), { ...session, hidden: Boolean(session.hidden), tabs: session.tabs.map(read) })),
        engine: code ? { code, message: code } : null,
        outdated: isOutdated(host),
        ...(unsharedWindows.has(host) && { lacksNames: true }),
        unsaved: params.has('unsaved') && host.startsWith('staging'),
        windowsBuild: host.startsWith('windows') ? 26100 : null
      }
    },
    async machinesOrder(ids) {
      machines.splice(0, machines.length, ...inOrder(machines, ids, 'id'))
      return machines.map((machine) => ({ ...machine }))
    },
    async sessionsOrder(machineId, names) {
      if (hidesSessions(machineId)) {
        return fail(hidesSessions(machineId))
      }
      sessions[machineId] = inOrder(sessions[machineId] || [], names, 'name')
    },
    async sessionHide(machineId, session, hidden) {
      if (hidesSessions(machineId)) {
        return fail(hidesSessions(machineId))
      }
      const target = (sessions[machineId] || []).find((item) => item.name === session)
      if (!target) {
        return fail('invalid_input')
      }
      target.hidden = hidden
    },
    async tabsOrder(machineId, session, names) {
      if (hidesSessions(machineId)) {
        return fail(hidesSessions(machineId))
      }
      const target = (sessions[machineId] || []).find((item) => item.name === session)
      if (!target) {
        return fail('invalid_input')
      }
      target.tabs = inOrder(target.tabs, names, 'tmuxName')
    },
    async machineRename(machineId, label) {
      const machine = machines.find((item) => item.id === machineId)
      machine.label = label
      return { ...machine }
    },
    async sessionRename(machineId, session, text) {
      if (!TYPED_NAME.test(text)) {
        return fail('invalid_name')
      }
      if (hidesSessions(machineId)) {
        return fail(hidesSessions(machineId))
      }
      const others = sessions[machineId].filter((item) => item.name !== session)
      if (others.some((item) => item.label === text)) {
        return fail('session_exists')
      }
      const target = sessions[machineId].find((item) => item.name === session)
      const name = freeName(suggestSessionName(text), others)
      target.tabs = target.tabs.map((item) => ({ ...item, tmuxName: item.tmuxName.replace(`drv_${session}_`, `drv_${name}_`) }))
      target.name = name
      target.label = text
      return name
    },
    async sessionDelete(machineId, session) {
      if (hidesSessions(machineId)) {
        return fail(hidesSessions(machineId))
      }
      sessions[machineId] = (sessions[machineId] || []).filter((item) => item.name !== session)
    },
    async sessionCreate(machineId) {
      if (stateOf(machineId)) {
        return fail(stateOf(machineId))
      }
      const list = sessions[machineId]
      const numbers = list.map((item) => Number(/^auto--(\d+)$/.exec(item.name)?.[1] || 0))
      const name = `auto--${Math.max(0, ...numbers) + 1}`
      const taken = new Set(list.map((item) => item.label))
      let label = 'dev'
      for (let suffix = 2; taken.has(label); suffix += 1) {
        label = `dev-${suffix}`
      }
      const created = { name, label, hidden: false, tabs: [tab(name, 'bash', 1, 0)] }
      list.push(created)
      return { ...created, tabs: created.tabs.map((item) => ({ ...item })) }
    },
    async tabCreate(machineId, session, kind, fromTab) {
      if (stateOf(machineId)) {
        return fail(stateOf(machineId))
      }
      const target = sessions[machineId].find((item) => item.name === session)
      if (!target) {
        return fail('invalid_name')
      }
      const from = target.tabs.find((item) => item.tmuxName === fromTab) || target.tabs[0]
      const index = Math.max(0, ...target.tabs.map((item) => item.index)) + 1
      const created = tab(session, kind, index, 0, from?.directory)
      target.tabs.push(created)
      return { ...created }
    },
    async tabRename(machineId, tmuxName, title) {
      const value = title.trim()
      if (value.length > 64 || /[|\p{Cc}]/u.test(value)) {
        return fail('invalid_input')
      }
      const found = (sessions[machineId] || []).flatMap((session) => session.tabs).find((item) => item.tmuxName === tmuxName)
      if (!found) {
        return fail('invalid_name')
      }
      found.title = value
    },
    async tabKill(machineId, tmuxName) {
      const list = sessions[machineId] || []
      for (const session of list) {
        session.tabs = session.tabs.filter((item) => item.tmuxName !== tmuxName)
      }
      sessions[machineId] = list.filter((session) => session.tabs.length > 0)
    },
    closeTerminals: async () => attached.clear(),
    async terminalOpen(machineId, tmuxName, cols, rows, handlers) {
      if (openingHangs) {
        openingHangs = false
        return new Promise(() => {})
      }
      const opening = machines.find((item) => item.id === machineId)
      const host = opening?.host || ''
      if (opening?.signIn === 'password' && passwordRefusalOf(opening)) {
        return fail(passwordRefusalOf(opening))
      }
      const drops = host.startsWith('lost') && !isBack(host)
      if (drops && dropped.has(tmuxName)) {
        await wait()
        return fail('timeout')
      }
      const program = createProgram(tmuxName, cols, params.get('menu'))
      if (params.get('menu') === 'question' && tmuxName.split('_')[2] === 'claude') {
        startAsking(machineId, tmuxName)
      }
      let shown = false
      setTimeout(() => {
        shown = true
        handlers.onData(textToBytes(program.banner()))
      }, Number(params.get('attach') || 30))
      if (drops) {
        dropped.add(tmuxName)
        setTimeout(() => handlers.onExit({ lost: true }), LOST_AFTER_MS)
      }
      if (refusesLater && opening?.signIn === 'password') {
        refusesLater = false
        setTimeout(() => {
          keptPasswords.delete(machineId)
          refusedPasswords.add(machineId)
          handlers.onExit({ lost: true })
        }, LOST_AFTER_MS)
      }
      const link = { machineId, handlers, silent: false }
      attached.add(link)
      return {
        async write(bytes) {
          if (link.silent) {
            return
          }
          const before = program.submitted()
          handlers.onData(textToBytes(program.echo(bytes)))
          if (params.has('asks') && program.submitted() > before) {
            startAsking(machineId, tmuxName)
          } else if (params.has('reply') && program.submitted() > before) {
            takeTurn(machineId, tmuxName, () => handlers.onData(textToBytes(STATE_REPORT)))
          }
        },
        async resize(next) {
          const screen = program.resize(next)
          if (screen && shown && !link.silent) {
            handlers.onData(textToBytes(screen))
          }
        },
        async close() {
          attached.delete(link)
        }
      }
    }
  }
}
