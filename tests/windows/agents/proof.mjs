import { spawn, spawnSync } from 'node:child_process'
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { dirname, join } from 'node:path'

const ENGINE = process.env.PROOF_ENGINE
const CONSOLE = process.env.PROOF_CONPTY
const WORK = process.env.PROOF_WORK
const ONLY = (process.env.PROOF_ONLY ?? '').split(',').filter(Boolean)
const CONSOLE_FILES = ['conpty.dll', 'OpenConsole.exe']
const COLS = 120
const ROWS = 40
const KEY = 'proof-not-a-key'
const HELLO = 'proofhello'
const WRITE = 'proofwrite'
const started = Date.now()
const fake = { port: 0, target: '', requests: [] }
const summary = []

const at = () => ((Date.now() - started) / 1000).toFixed(1)
const say = (text) => console.log(`[${at()}] ${text}`)
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

function textOf(message) {
  if (!message) return ''
  if (typeof message.content === 'string') return message.content
  return (message.content ?? []).map((block) => block.text ?? '').join(' ')
}

function inputFor(tool) {
  const properties = tool.input_schema?.properties ?? {}
  const required = tool.input_schema?.required ?? Object.keys(properties)
  const input = {}
  for (const key of required) {
    const type = properties[key]?.type
    if (/path|file/i.test(key)) input[key] = fake.target
    else if (/content|text/i.test(key)) input[key] = 'proof\n'
    else if (/command/i.test(key)) input[key] = 'mkdir proof-folder'
    else if (type === 'boolean') input[key] = false
    else if (type === 'number' || type === 'integer') input[key] = 1
    else if (type === 'array') input[key] = []
    else if (type === 'object') input[key] = {}
    else input[key] = 'proof'
  }
  return input
}

function chosenTool(tools) {
  const named = (pattern) => tools.find((tool) => pattern.test(tool.name ?? ''))
  return named(/^write$/i) ?? named(/^(bash|shell)$/i) ?? named(/write|edit/i)
}

function decided(body) {
  const tools = body.tools ?? []
  const last = body.messages?.at(-1)
  const result = Array.isArray(last?.content) && last.content.some((block) => block.type === 'tool_result')
  if (tools.length === 0) return { kind: 'text', text: 'Proof', wait: 0 }
  if (result) return { kind: 'text', text: 'proof-finished', wait: 1500 }
  const tool = chosenTool(tools)
  if (textOf(last).includes(WRITE) && tool) return { kind: 'tool', tool, input: inputFor(tool), wait: 4000 }
  return { kind: 'text', text: 'proof-hello-answer', wait: 7000 }
}

function events(body, decision) {
  const usage = { input_tokens: 10, output_tokens: 1, cache_creation_input_tokens: 0, cache_read_input_tokens: 0 }
  const message = {
    id: `msg_proof${fake.requests.length}`,
    type: 'message',
    role: 'assistant',
    model: body.model ?? 'proof-model',
    content: [],
    stop_reason: null,
    stop_sequence: null,
    usage
  }
  const block =
    decision.kind === 'tool'
      ? { type: 'tool_use', id: `toolu_proof${fake.requests.length}`, name: decision.tool.name, input: {} }
      : { type: 'text', text: '' }
  const delta =
    decision.kind === 'tool'
      ? { type: 'input_json_delta', partial_json: JSON.stringify(decision.input) }
      : { type: 'text_delta', text: decision.text }
  const reason = decision.kind === 'tool' ? 'tool_use' : 'end_turn'
  return {
    first: [{ type: 'message_start', message }, { type: 'ping' }],
    rest: [
      { type: 'content_block_start', index: 0, content_block: block },
      { type: 'content_block_delta', index: 0, delta },
      { type: 'content_block_stop', index: 0 },
      { type: 'message_delta', delta: { stop_reason: reason, stop_sequence: null }, usage: { output_tokens: 5 } },
      { type: 'message_stop' }
    ]
  }
}

function whole(body, decision) {
  const content =
    decision.kind === 'tool'
      ? [{ type: 'tool_use', id: 'toolu_proof', name: decision.tool.name, input: decision.input }]
      : [{ type: 'text', text: decision.text }]
  return {
    id: 'msg_proof',
    type: 'message',
    role: 'assistant',
    model: body.model ?? 'proof-model',
    content,
    stop_reason: decision.kind === 'tool' ? 'tool_use' : 'end_turn',
    stop_sequence: null,
    usage: { input_tokens: 10, output_tokens: 5 }
  }
}

async function answerMessages(body, response) {
  const decision = decided(body)
  const tools = (body.tools ?? []).length
  const what = decision.kind === 'tool' ? `tool ${decision.tool.name} ${Object.keys(decision.input).join(',')}` : decision.text
  fake.requests.push(`messages stream=${Boolean(body.stream)} tools=${tools} -> ${what}`)
  if (!body.stream) {
    await pause(decision.wait)
    response.writeHead(200, { 'content-type': 'application/json' })
    return response.end(JSON.stringify(whole(body, decision)))
  }
  const sent = events(body, decision)
  const write = (event) => response.write(`event: ${event.type}\ndata: ${JSON.stringify(event)}\n\n`)
  response.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache' })
  sent.first.forEach(write)
  await pause(decision.wait)
  sent.rest.forEach(write)
  return response.end()
}

function serve(request, response) {
  const path = new URL(request.url, 'http://127.0.0.1').pathname
  const chunks = []
  request.on('data', (chunk) => chunks.push(chunk))
  request.on('end', () => {
    const json = (status, value) => {
      response.writeHead(status, { 'content-type': 'application/json' })
      response.end(JSON.stringify(value))
    }
    try {
      if (request.method === 'POST' && path.endsWith('/messages')) {
        return answerMessages(JSON.parse(Buffer.concat(chunks).toString('utf8')), response).catch((err) => {
          console.error(err)
          response.end()
        })
      }
      fake.requests.push(`${request.method} ${path}`)
      if (path.endsWith('/count_tokens')) return json(200, { input_tokens: 10 })
      if (path.endsWith('/models')) return json(200, { data: [], has_more: false, first_id: null, last_id: null })
      return json(404, { type: 'error', error: { type: 'not_found_error', message: 'not found' } })
    } catch (err) {
      console.error(err)
      return json(400, { type: 'error', error: { type: 'invalid_request_error', message: 'bad request' } })
    }
  })
}

function listening() {
  return new Promise((resolve) => {
    const server = createServer(serve)
    server.listen(0, '127.0.0.1', () => {
      fake.port = server.address().port
      resolve(server)
    })
  })
}

function kept(names) {
  const found = {}
  for (const name of names) {
    const held = Object.keys(process.env).find((key) => key.toLowerCase() === name.toLowerCase())
    if (held) found[held] = process.env[held]
  }
  return found
}

function environment(home, folders, more) {
  const root = process.env.SystemRoot
  const empty = join(home, 'no-program-files')
  mkdirSync(empty, { recursive: true })
  for (const part of ['AppData\\Roaming', 'AppData\\Local\\Temp']) mkdirSync(join(home, part), { recursive: true })
  const path = [...folders, dirname(process.execPath), `${root}\\System32`, root, `${root}\\System32\\WindowsPowerShell\\v1.0`]
  const git = 'C:\\Program Files\\Git'
  if (existsSync(git)) path.push(`${git}\\cmd`)
  const bash = `${git}\\bin\\bash.exe`
  return {
    ...kept(['SystemRoot', 'SystemDrive', 'windir', 'ComSpec', 'PATHEXT', 'ProgramData', 'ProgramW6432', 'ProgramFiles(x86)']),
    ...kept(['USERNAME', 'USERDOMAIN', 'COMPUTERNAME', 'NUMBER_OF_PROCESSORS', 'PROCESSOR_ARCHITECTURE', 'OS', 'PUBLIC']),
    ProgramFiles: empty,
    USERPROFILE: home,
    HOMEDRIVE: home.slice(0, 2),
    HOMEPATH: home.slice(2),
    APPDATA: join(home, 'AppData\\Roaming'),
    LOCALAPPDATA: join(home, 'AppData\\Local'),
    TEMP: join(home, 'AppData\\Local\\Temp'),
    TMP: join(home, 'AppData\\Local\\Temp'),
    PATH: path.join(';'),
    PSExecutionPolicyPreference: 'Restricted',
    ...(existsSync(bash) ? { CLAUDE_CODE_GIT_BASH_PATH: bash } : {}),
    ...more
  }
}

class Engine {
  constructor(label, env) {
    this.folder = join(WORK, `engine-${label}`)
    mkdirSync(this.folder, { recursive: true })
    this.program = join(this.folder, 'drover-engine.exe')
    copyFileSync(ENGINE, this.program)
    for (const file of CONSOLE_FILES) copyFileSync(join(CONSOLE, file), join(this.folder, file))
    this.env = { ...env, DROVER_ENGINE_NAMESPACE: `proof-${process.pid}-${label}` }
  }

  run(words) {
    const done = spawnSync(this.program, words, { env: this.env, encoding: 'utf8', timeout: 60000 })
    return { code: done.status, out: done.stdout ?? '', err: (done.stderr ?? '').trim() }
  }

  state(tab) {
    const marker = `//state|${tab}|`
    const line = this.run(['list']).out.split('\n').find((row) => row.startsWith(marker))
    if (!line) return 'none'
    const [word, kind] = line.slice(marker.length).split('|')
    return kind ? `${word}(${kind})` : word
  }
}

class Window {
  constructor(engine, tab) {
    const words = ['attach', tab, '--frames', '--cols', String(COLS), '--rows', String(ROWS)]
    this.process = spawn(engine.program, words, { env: engine.env, stdio: ['pipe', 'pipe', 'inherit'] })
    this.seen = ''
    this.last = Date.now()
    this.mark = 0
    this.scanned = 0
    this.answered = { attributes: 0, mode: 0, position: 0 }
    this.reports = []
    this.queries = 0
    this.process.stdout.on('data', (chunk) => this.took(chunk))
  }

  took(chunk) {
    this.seen += chunk.toString('latin1')
    this.last = Date.now()
    this.answer()
    this.scan()
  }

  count(pattern) {
    return (this.seen.match(pattern) ?? []).length
  }

  answer() {
    const asked = {
      attributes: [/\x1b\[0?c/g, '\x1b[?1;2c'],
      mode: [/\x1b\[\?2026\$p/g, '\x1b[?2026;2$y'],
      position: [/\x1b\[6n/g, '\x1b[1;1R']
    }
    for (const [name, [pattern, reply]] of Object.entries(asked)) {
      for (let given = this.answered[name]; given < this.count(pattern); given += 1) this.send(reply)
      this.answered[name] = this.count(pattern)
    }
  }

  scan() {
    const pattern = /\x1b\]7501;([^\x07\x1b]*)(?:\x07|\x1b\\)/g
    pattern.lastIndex = this.scanned
    for (let match = pattern.exec(this.seen); match; match = pattern.exec(this.seen)) {
      this.scanned = pattern.lastIndex
      if (match[1] === '?') {
        this.queries += 1
        this.reports.push(`${at()} query`)
        continue
      }
      const fields = match[1].split(':').filter((pair) => /^(state|kind|id|app)=/.test(pair))
      this.reports.push(`${at()} ${fields.join(':')}`)
    }
  }

  send(text) {
    const payload = Buffer.from(text, 'utf8')
    const header = Buffer.from([0, payload.length >> 8, payload.length & 255])
    this.process.stdin.write(Buffer.concat([header, payload]))
  }

  screen(from = this.mark) {
    const text = Buffer.from(this.seen.slice(from), 'latin1')
      .toString('utf8')
      .replace(/\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)/g, '')
      .replace(/\x1b\[\d*;?\d*[Hf]/g, '\n')
      .replace(/\x1b\[\d*C/g, ' ')
      .replace(/\x1b\[[0-?]*[ -/]*[@-~]/g, '')
      .replace(/\x1b[()][0-9A-B]|\x1b[@-Z\\^_=>]/g, '')
      .replace(/[^\x20-\x7e\n]/g, ' ')
      .replace(/ {2,}/g, ' ')
      .replace(/\n[ \n]*/g, '\n')
    return text
  }

  shown(label) {
    const text = this.screen()
    say(`--- screen: ${label} (${text.length} characters, the last 1500)`)
    console.log(text.slice(-1500))
    say('--- end of screen')
    this.mark = this.seen.length
  }

  close() {
    this.process.kill()
  }
}

async function until(limit, check) {
  const deadline = Date.now() + limit
  while (Date.now() < deadline) {
    const found = await check()
    if (found) return found
    await pause(300)
  }
  return null
}

async function settled(window, dialogs, least, most) {
  const begun = Date.now()
  let handled = 0
  let pressed = 0
  await until(most, async () => {
    const text = window.screen(handled)
    const dialog = pressed < 8 && dialogs.find(([pattern]) => pattern.test(text))
    if (dialog && Date.now() - window.last > 800) {
      say(`dialog ${dialog[0]} -> key`)
      handled = window.seen.length
      pressed += 1
      window.send(dialog[1])
      await pause(1500)
      return false
    }
    return Date.now() - begun > least && Date.now() - window.last > 4000
  })
}

async function followed(engine, tab, limit, enough) {
  const begun = Date.now()
  const line = []
  await until(limit, () => {
    const state = engine.state(tab)
    if (line.at(-1)?.state !== state) line.push({ state, after: ((Date.now() - begun) / 1000).toFixed(1) })
    return enough(line.map((entry) => entry.state))
  })
  return line
}

const told = (line) => line.map((entry) => `${entry.state}@${entry.after}s`).join(' -> ')
const has = (states, word) => states.some((state) => state.startsWith(word))
const rests = (states) => ['done', 'none'].some((word) => states.at(-1).startsWith(word))

async function typed(window, text) {
  window.send(text)
  await pause(800)
  window.send('\r')
}

async function turns(engine, tab, window, result) {
  result.before = engine.state(tab)
  await typed(window, `${HELLO} please`)
  const first = await followed(engine, tab, 45000, (states) => has(states, 'working') && rests(states) && states.length > 1)
  result.hello = told(first)
  window.shown('after the first prompt')
  await typed(window, `${WRITE} please`)
  const second = await followed(engine, tab, 45000, (states) => has(states, 'waiting'))
  result.write = told(second)
  window.shown('while the permission is asked')
  window.send('\r')
  const third = await followed(engine, tab, 30000, (states) => states.length > 1 && rests(states))
  result.allowed = told(third)
  if (has([third.at(-1).state], 'waiting')) {
    window.send('\x1b')
    result.refused = told(await followed(engine, tab, 15000, (states) => states.length > 1 && rests(states)))
  }
  window.shown('after the permission')
}

async function proof(spec) {
  if (ONLY.length > 0 && !ONLY.includes(spec.label)) return
  say(`===== ${spec.label}: ${spec.title}`)
  const home = join(WORK, `home-${spec.label}`)
  const project = join(WORK, `project-${spec.label}`)
  mkdirSync(home, { recursive: true })
  mkdirSync(project, { recursive: true })
  fake.target = join(project, 'proof.txt')
  fake.requests = []
  spec.prepare?.(home, project)
  const engine = new Engine(spec.label, environment(home, spec.folders, spec.env ?? {}))
  const result = { label: spec.label, title: spec.title }
  const version = spawnSync(process.env.ComSpec, ['/d', '/c', `${spec.word}.cmd`, '--version'], {
    env: engine.env,
    cwd: project,
    encoding: 'utf8',
    timeout: 60000
  })
  result.version = `${(version.stdout ?? '').trim().split('\n').at(-1)}`
  const created = engine.run(['new', spec.tab, '--directory', project])
  say(`new: ${created.code} ${created.err}`)
  const window = new Window(engine, spec.tab)
  try {
    await pause(3000)
    say(`row: ${engine.run(['list']).out.split('\n').filter((row) => row.startsWith('//|')).join(' ')}`)
    if (spec.typed) await typedWord(window, spec, result)
    if (result.started !== false) {
      await settled(window, spec.dialogs ?? [], 12000, 60000)
      window.shown('ready')
      await turns(engine, spec.tab, window, result)
    }
  } finally {
    result.queries = window.queries
    result.reports = window.reports
    result.requests = fake.requests
    window.close()
    say(`kill: ${engine.run(['kill', spec.tab]).code}, stop: ${engine.run(['stop']).code}`)
  }
  summary.push(result)
  say(`result ${JSON.stringify(result, null, 1)}`)
}

async function typedWord(window, spec, result) {
  await typed(window, 'Write-Output ("shell-" + $PSVersionTable.PSVersion.Major + "-" + (Get-ExecutionPolicy) + "-" + @(Get-Alias -Name claude -ErrorAction Ignore).Count)')
  await until(20000, () => /shell-\d+-\w+-\d/.test(window.screen(0)))
  result.shell = (window.screen(0).match(/shell-\d+-\w+-\d/) ?? ['not shown'])[0]
  window.shown('the shell')
  await typed(window, spec.word)
  await pause(6000)
  const refused = /running scripts is disabled|UnauthorizedAccess|PSSecurityException/i.test(window.screen())
  result.typedWord = refused ? 'refused by the execution policy' : 'not refused'
  window.shown(`after typing ${spec.word}`)
  if (!refused) return
  if (!spec.thenBatch) {
    result.started = false
    return
  }
  await typed(window, `${spec.word}.cmd`)
  result.typedBatch = 'typed after the refusal'
}

const CLAUDE_DIALOGS = [
  [/trust/i, '\r'],
  [/text style|choose.{0,20}theme/i, '\r'],
  [/press enter to continue/i, '\r'],
  [/use this api key/i, '\x1b[A\r']
]

function claudeHome(home, project) {
  const settings = {
    hasCompletedOnboarding: true,
    theme: 'dark',
    numStartups: 3,
    autoUpdates: false,
    projects: { [project.replaceAll('\\', '/')]: { hasTrustDialogAccepted: true, hasCompletedProjectOnboarding: true } }
  }
  writeFileSync(join(home, '.claude.json'), JSON.stringify(settings))
  mkdirSync(join(home, '.claude'), { recursive: true })
  writeFileSync(join(home, '.claude', 'settings.json'), JSON.stringify({ permissions: { defaultMode: 'default' } }))
}

function claudeEnv() {
  return {
    ANTHROPIC_BASE_URL: `http://127.0.0.1:${fake.port}`,
    ANTHROPIC_AUTH_TOKEN: KEY,
    CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: '1',
    DISABLE_AUTOUPDATER: '1',
    DISABLE_TELEMETRY: '1',
    DISABLE_ERROR_REPORTING: '1'
  }
}

function opencodeTwo(home, project) {
  const config = {
    $schema: 'https://opencode.ai/config.json',
    model: 'proof/proof-model',
    update: 'disable',
    providers: {
      proof: {
        name: 'Proof',
        package: '@opencode/ai/providers/anthropic-compatible',
        settings: { baseURL: `http://127.0.0.1:${fake.port}/v1`, apiKey: KEY },
        models: { 'proof-model': { name: 'Proof model', capabilities: { tools: true }, limit: { context: 200000, output: 8192 } } }
      }
    },
    permissions: [
      { action: 'edit', resource: '*', effect: 'ask' },
      { action: 'shell', resource: '*', effect: 'ask' }
    ]
  }
  writeFileSync(join(project, 'opencode.json'), JSON.stringify(config, null, 2))
}

function opencodeOne(home, project) {
  const config = {
    $schema: 'https://opencode.ai/config.json',
    model: 'proof/proof-model',
    small_model: 'proof/proof-model',
    autoupdate: false,
    share: 'disabled',
    provider: {
      proof: {
        npm: '@ai-sdk/anthropic',
        name: 'Proof',
        options: { baseURL: `http://127.0.0.1:${fake.port}/v1`, apiKey: KEY },
        models: { 'proof-model': { name: 'Proof model', tool_call: true, limit: { context: 200000, output: 8192 } } }
      }
    },
    permission: { edit: 'ask', bash: 'ask' }
  }
  writeFileSync(join(project, 'opencode.json'), JSON.stringify(config, null, 2))
}

function shimShown(folder, word) {
  const file = join(folder, `${word}.cmd`)
  if (!existsSync(file)) return say(`no ${word}.cmd in its folder`)
  const names = ['', '.cmd', '.ps1', '.exe'].filter((ending) => existsSync(join(folder, `${word}${ending}`)))
  say(`files for ${word}: ${names.map((ending) => word + ending).join(', ')}; node.exe beside: ${existsSync(join(folder, 'node.exe'))}`)
  say(`--- ${word}.cmd`)
  console.log(readFileSync(file, 'utf8').replaceAll(folder, '<folder>'))
  return say('--- end')
}

async function main() {
  const server = await listening()
  const claude = process.env.PROOF_PREFIX_CLAUDE
  const beside = process.env.PROOF_PREFIX_CLAUDE_BESIDE
  const two = process.env.PROOF_PREFIX_OPENCODE2
  const one = process.env.PROOF_PREFIX_OPENCODE1
  shimShown(claude, 'claude')
  shimShown(two, 'opencode')
  shimShown(one, 'opencode')
  const specs = [
    { label: 'claude-tab', title: 'Claude Code in a Claude tab', word: 'claude', tab: 'drv_proof_claude_1', folders: [claude], prepare: claudeHome, env: claudeEnv(), dialogs: CLAUDE_DIALOGS },
    { label: 'claude-typed', title: 'claude typed in a PowerShell tab, usual npm folders', word: 'claude', tab: 'drv_proof_bash_1', folders: [claude], prepare: claudeHome, env: claudeEnv(), dialogs: CLAUDE_DIALOGS, typed: true, thenBatch: true },
    { label: 'claude-beside', title: 'claude typed in a PowerShell tab, node.exe beside the script', word: 'claude', tab: 'drv_proof_bash_1', folders: [beside], prepare: claudeHome, env: claudeEnv(), dialogs: CLAUDE_DIALOGS, typed: true },
    { label: 'opencode2-tab', title: 'OpenCode 2 in an OpenCode tab', word: 'opencode', tab: 'drv_proof_opencode_1', folders: [two], prepare: opencodeTwo },
    { label: 'opencode1-tab', title: 'OpenCode 1 in an OpenCode tab', word: 'opencode', tab: 'drv_proof_opencode_1', folders: [one], prepare: opencodeOne }
  ]
  for (const spec of specs) {
    try {
      await proof(spec)
    } catch (err) {
      console.error(err)
      summary.push({ label: spec.label, failed: String(err) })
    }
  }
  server.close()
  console.log('===== SUMMARY')
  for (const result of summary) {
    const { requests, reports, ...short } = result
    console.log(JSON.stringify({ ...short, reports: (reports ?? []).length, requests: (requests ?? []).length }))
  }
  process.exit(0)
}

main().catch((err) => {
  console.error(err)
  process.exit(1)
})
