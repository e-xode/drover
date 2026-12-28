import { spawn, spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { join } from 'node:path'

const ENGINE = process.env.PROOF_ENGINE
const WORK = process.env.PROOF_WORK
const PREFIXES = process.env.PROOF_PREFIXES
const ONLY = (process.env.PROOF_ONLY ?? '').split(',').filter(Boolean)
const WINDOWS = process.platform === 'win32'
const COLS = 120
const ROWS = 40
const KEY = 'proof-not-a-key'
const MODEL = 'proof-model'
const HELLO = 'proofhello'
const WRITE = 'proofwrite'
const started = Date.now()
const fake = { port: 0, target: '', project: '', requests: [] }
const summary = []

const at = () => ((Date.now() - started) / 1000).toFixed(1)
const say = (text) => console.log(`[${at()}] ${text}`)
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

function textOf(content) {
  if (typeof content === 'string') return content
  if (!Array.isArray(content)) return ''
  return content.map((part) => part.text ?? part.content ?? '').join(' ')
}

function asked(body) {
  const messages = body.messages ?? body.input ?? []
  const list = typeof messages === 'string' ? [{ role: 'user', content: messages }] : messages
  const last = list.at(-1) ?? {}
  const afterTool =
    last.role === 'tool' ||
    /_output$/.test(last.type ?? '') ||
    (Array.isArray(last.content) && last.content.some((block) => block.type === 'tool_result'))
  const user = list.filter((item) => item.role === 'user').at(-1)
  const tools = (body.tools ?? [])
    .map((tool) => ({
      name: tool.name ?? tool.function?.name,
      schema: tool.input_schema ?? tool.parameters ?? tool.function?.parameters ?? {},
      type: tool.type ?? 'function'
    }))
    .filter((tool) => tool.name && tool.type !== 'custom')
  return { afterTool, text: textOf(user?.content), tools }
}

function inputFor(tool) {
  const properties = tool.schema?.properties ?? {}
  const required = tool.schema?.required ?? Object.keys(properties)
  const input = {}
  for (const key of required) {
    const type = properties[key]?.type
    if (/^(command|cmd)$/i.test(key)) input[key] = type === 'array' ? ['bash', '-lc', 'mkdir proof-folder'] : 'mkdir proof-folder'
    else if (/dir/i.test(key)) input[key] = fake.project
    else if (/path|file/i.test(key)) input[key] = fake.target
    else if (/content|text/i.test(key)) input[key] = 'proof\n'
    else if (/command/i.test(key)) input[key] = 'mkdir proof-folder'
    else if (type === 'boolean') input[key] = false
    else if (type === 'number' || type === 'integer') input[key] = 1
    else if (type === 'array') input[key] = []
    else if (type === 'object') input[key] = {}
    else input[key] = 'proof'
  }
  if (properties.sandbox_permissions) input.sandbox_permissions = 'require_escalated'
  if (properties.justification) input.justification = 'proof'
  return input
}

function chosenTool(tools) {
  const named = (pattern) => tools.find((tool) => pattern.test(tool.name))
  return (
    named(/^(write|write_file|create)$/i) ??
    named(/^(bash|shell|exec_command|shell_command|run_shell_command|run_in_terminal|powershell)$/i) ??
    named(/write|create_file/i) ??
    named(/shell|bash|exec/i)
  )
}

function decided(body) {
  const { afterTool, text, tools } = asked(body)
  if (tools.length === 0) return { kind: 'text', text: 'Proof', wait: 0 }
  if (afterTool) return { kind: 'text', text: 'proof-finished', wait: 1500 }
  const tool = chosenTool(tools)
  if (text.includes(WRITE) && tool) return { kind: 'tool', tool, input: inputFor(tool), wait: 4000 }
  return { kind: 'text', text: 'proof-hello-answer', wait: 7000 }
}

function noted(api, body, decision) {
  const what = decision.kind === 'tool' ? `tool ${decision.tool.name} ${Object.keys(decision.input).join(',')}` : decision.text
  const names = (body.tools ?? []).map((tool) => tool.name ?? tool.function?.name ?? tool.type).join(',')
  fake.requests.push(`${api} stream=${Boolean(body.stream)} tools=[${names}] -> ${what}`)
}

function stream(response) {
  response.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache' })
  return (event, data) => response.write(`${event ? `event: ${event}\n` : ''}data: ${typeof data === 'string' ? data : JSON.stringify(data)}\n\n`)
}

async function answerMessages(body, response) {
  const decision = decided(body)
  noted('messages', body, decision)
  const usage = { input_tokens: 10, output_tokens: 1, cache_creation_input_tokens: 0, cache_read_input_tokens: 0 }
  const id = fake.requests.length
  const content =
    decision.kind === 'tool'
      ? [{ type: 'tool_use', id: `toolu_proof${id}`, name: decision.tool.name, input: decision.input }]
      : [{ type: 'text', text: decision.text }]
  const reason = decision.kind === 'tool' ? 'tool_use' : 'end_turn'
  const message = { id: `msg_proof${id}`, type: 'message', role: 'assistant', model: body.model ?? MODEL, content: [], stop_reason: null, stop_sequence: null, usage }
  if (!body.stream) {
    await pause(decision.wait)
    response.writeHead(200, { 'content-type': 'application/json' })
    return response.end(JSON.stringify({ ...message, content, stop_reason: reason }))
  }
  const write = stream(response)
  const send = (event) => write(event.type, event)
  send({ type: 'message_start', message })
  send({ type: 'ping' })
  await pause(decision.wait)
  const block = decision.kind === 'tool' ? { ...content[0], input: {} } : { type: 'text', text: '' }
  const delta =
    decision.kind === 'tool'
      ? { type: 'input_json_delta', partial_json: JSON.stringify(decision.input) }
      : { type: 'text_delta', text: decision.text }
  send({ type: 'content_block_start', index: 0, content_block: block })
  send({ type: 'content_block_delta', index: 0, delta })
  send({ type: 'content_block_stop', index: 0 })
  send({ type: 'message_delta', delta: { stop_reason: reason, stop_sequence: null }, usage: { output_tokens: 5 } })
  send({ type: 'message_stop' })
  return response.end()
}

async function answerChat(body, response) {
  const decision = decided(body)
  noted('chat', body, decision)
  const id = `chatcmpl-proof${fake.requests.length}`
  const call = decision.kind === 'tool' && {
    id: `call_proof${fake.requests.length}`,
    type: 'function',
    function: { name: decision.tool.name, arguments: JSON.stringify(decision.input) }
  }
  const usage = { prompt_tokens: 10, completion_tokens: 5, total_tokens: 15 }
  const reason = call ? 'tool_calls' : 'stop'
  if (!body.stream) {
    await pause(decision.wait)
    const message = call ? { role: 'assistant', content: null, tool_calls: [call] } : { role: 'assistant', content: decision.text }
    response.writeHead(200, { 'content-type': 'application/json' })
    return response.end(JSON.stringify({ id, object: 'chat.completion', created: 1, model: body.model ?? MODEL, choices: [{ index: 0, message, finish_reason: reason }], usage }))
  }
  const write = stream(response)
  const chunk = (delta, finish = null, more = {}) =>
    write('', { id, object: 'chat.completion.chunk', created: 1, model: body.model ?? MODEL, choices: [{ index: 0, delta, finish_reason: finish }], ...more })
  chunk({ role: 'assistant', content: '' })
  await pause(decision.wait)
  if (call) chunk({ tool_calls: [{ index: 0, ...call }] })
  else chunk({ content: decision.text })
  chunk({}, reason)
  write('', { id, object: 'chat.completion.chunk', created: 1, model: body.model ?? MODEL, choices: [], usage })
  write('', '[DONE]')
  return response.end()
}

async function answerResponses(body, response) {
  const decision = decided(body)
  noted('responses', body, decision)
  const number = fake.requests.length
  const id = `resp_proof${number}`
  const item =
    decision.kind === 'tool'
      ? { type: 'function_call', id: `fc_proof${number}`, call_id: `call_proof${number}`, name: decision.tool.name, arguments: JSON.stringify(decision.input), status: 'completed' }
      : { type: 'message', id: `msg_proof${number}`, role: 'assistant', status: 'completed', content: [{ type: 'output_text', text: decision.text, annotations: [] }] }
  const usage = { input_tokens: 10, input_tokens_details: { cached_tokens: 0 }, output_tokens: 5, output_tokens_details: { reasoning_tokens: 0 }, total_tokens: 15 }
  const whole = { id, object: 'response', created_at: 1, status: 'completed', model: body.model ?? MODEL, output: [item], usage }
  if (!body.stream) {
    await pause(decision.wait)
    response.writeHead(200, { 'content-type': 'application/json' })
    return response.end(JSON.stringify(whole))
  }
  const write = stream(response)
  const send = (event) => write(event.type, event)
  send({ type: 'response.created', response: { ...whole, status: 'in_progress', output: [], usage: null } })
  await pause(decision.wait)
  send({ type: 'response.output_item.added', output_index: 0, item: { ...item, status: 'in_progress' } })
  if (decision.kind !== 'tool') send({ type: 'response.output_text.delta', item_id: item.id, output_index: 0, content_index: 0, delta: decision.text })
  send({ type: 'response.output_item.done', output_index: 0, item })
  send({ type: 'response.completed', response: whole })
  return response.end()
}

const ROUTES = [
  [/\/messages$/, answerMessages],
  [/\/chat\/completions$/, answerChat],
  [/\/responses$/, answerResponses]
]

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
      const route = request.method === 'POST' && ROUTES.find(([pattern]) => pattern.test(path))
      if (route) {
        return route[1](JSON.parse(Buffer.concat(chunks).toString('utf8')), response).catch((err) => {
          console.error(err)
          response.end()
        })
      }
      fake.requests.push(`${request.method} ${path}`)
      if (path.endsWith('/count_tokens')) return json(200, { input_tokens: 10 })
      if (path.endsWith('/models')) {
        const model = { id: MODEL, object: 'model', created: 1, owned_by: 'proof', type: 'model', display_name: 'Proof model' }
        return json(200, { object: 'list', data: [model], has_more: false, first_id: MODEL, last_id: MODEL })
      }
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

function environment(label, home, folders, more) {
  const separator = WINDOWS ? ';' : ':'
  const runtime = join(WORK, `rt-${label}`)
  mkdirSync(runtime, { recursive: true })
  const path = [...folders, process.env.PATH].join(separator)
  const places = WINDOWS
    ? { USERPROFILE: home, APPDATA: join(home, 'AppData', 'Roaming'), LOCALAPPDATA: join(home, 'AppData', 'Local'), DROVER_ENGINE_NAMESPACE: `proof-${process.pid}-${label}` }
    : { HOME: home, XDG_CONFIG_HOME: join(home, '.config'), XDG_DATA_HOME: join(home, '.local', 'share'), XDG_STATE_HOME: join(home, '.local', 'state'), XDG_CACHE_HOME: join(home, '.cache'), DROVER_ENGINE_RUNTIME_DIR: runtime }
  const kept = { ...process.env }
  for (const name of Object.keys(kept)) if (/^(GITHUB_|ACTIONS_|RUNNER_|CI$|npm_|INPUT_)/.test(name)) delete kept[name]
  return { ...kept, ...places, PATH: path, Path: undefined, TERM: 'xterm-256color', LANG: 'C.UTF-8', ...more }
}

class Engine {
  constructor(env) {
    this.program = ENGINE
    this.env = env
  }

  run(words) {
    const done = spawnSync(this.program, words, { env: this.env, encoding: 'utf8', timeout: 60000 })
    return { code: done.status, out: done.stdout ?? '', err: (done.stderr ?? '').trim() }
  }

  rows() {
    return this.run(['list']).out.split('\n')
  }

  state(tab) {
    const marker = `//state|${tab}|`
    const line = this.rows().find((row) => row.startsWith(marker))
    if (!line) return 'none'
    const [word, kind] = line.slice(marker.length).split('|')
    return kind ? `${word}(${kind})` : word
  }

  agent(tab) {
    const row = this.rows().find((line) => line.startsWith(`//|${tab}|`))
    return row ? row.split('|')[6] || '-' : 'no row'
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
    const questions = {
      attributes: [/\x1b\[0?c/g, '\x1b[?1;2c'],
      mode: [/\x1b\[\?2026\$p/g, '\x1b[?2026;2$y'],
      position: [/\x1b\[6n/g, '\x1b[1;1R']
    }
    for (const [name, [pattern, reply]] of Object.entries(questions)) {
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
    return Buffer.from(this.seen.slice(from), 'latin1')
      .toString('utf8')
      .replace(/\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)/g, '')
      .replace(/\x1b\[\d*;?\d*[Hf]/g, '\n')
      .replace(/\x1b\[\d*C/g, ' ')
      .replace(/\x1b\[[0-?]*[ -/]*[@-~]/g, '')
      .replace(/\x1b[()][0-9A-B]|\x1b[@-Z\\^_=>]/g, '')
      .replace(/[^\x20-\x7e\n]/g, ' ')
      .replace(/ {2,}/g, ' ')
      .replace(/\n[ \n]*/g, '\n')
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
    const state = engine.read ? engine.read() : engine.state(tab)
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

async function turns(engine, spec, window, result) {
  const tab = spec.tab
  result.before = engine.state(tab)
  result.recognised = engine.agent(tab)
  await typed(window, `${HELLO} please`)
  const first = await followed(engine, tab, 45000, (states) => has(states, 'working') && rests(states) && states.length > 1)
  result.hello = told(first)
  window.shown('after the first prompt')
  await typed(window, `${WRITE} please`)
  const second = await followed(engine, tab, 45000, (states) => has(states, 'waiting'))
  result.write = told(second)
  window.shown('while the permission is asked')
  window.send(spec.allow ?? '\r')
  const third = await followed(engine, tab, 30000, (states) => states.length > 1 && rests(states))
  result.allowed = told(third)
  if (has([third.at(-1).state], 'waiting')) {
    window.send('\x1b')
    result.refused = told(await followed(engine, tab, 15000, (states) => states.length > 1 && rests(states)))
  }
  window.shown('after the permission')
  if (spec.leave) {
    await typed(window, spec.leave)
    await pause(4000)
    result.left = `${engine.state(tab)} / ${engine.agent(tab)}`
    window.shown('after leaving')
  }
}

const MIRROR = 'drv_proof_bash_2'

async function mirrored(engine, spec, project) {
  const created = engine.run(['new', MIRROR, '--directory', project])
  say(`second tab: ${created.code} ${created.err}`)
  const window = new Window(engine, MIRROR)
  await pause(2000)
  await typed(window, 'echo "token=[$DROVER_TAB]"')
  const token = await until(15000, () => window.screen(0).match(/token=\[([0-9a-f-]+)\]/)?.[1])
  say(`the reporter of the hook is given the second tab: ${token ? 'token read' : 'no token'}`)
  engine.read = () => `${engine.state(spec.tab)}+hook:${engine.state(MIRROR)}`
  return { window, token }
}

async function proof(spec) {
  if (ONLY.length > 0 && !ONLY.includes(spec.label)) return
  say(`===== ${spec.label}: ${spec.title}`)
  const home = join(WORK, `home-${spec.label}`)
  const project = join(WORK, `project-${spec.label}`)
  mkdirSync(home, { recursive: true })
  mkdirSync(project, { recursive: true })
  fake.target = join(project, 'proof.txt')
  fake.project = project
  fake.requests = []
  const env = environment(spec.label, home, spec.folders, spec.env?.(home, project) ?? {})
  spec.prepare?.(home, project)
  const engine = new Engine(env)
  const result = { label: spec.label, title: spec.title }
  const version = spawnSync(spec.word, ['--version'], { env, cwd: project, encoding: 'utf8', timeout: 60000, shell: WINDOWS })
  result.version = `${(version.stdout ?? '').trim().split('\n').at(-1)}`
  for (const words of spec.before ?? []) {
    const done = engine.run(words)
    say(`${words.join(' ')}: ${done.code} ${done.out.trim()} ${done.err}`)
  }
  spec.inspect?.(home)
  const created = engine.run(['new', spec.tab, '--directory', project])
  say(`new: ${created.code} ${created.err}`)
  const window = new Window(engine, spec.tab)
  const beside = spec.mirror && (await mirrored(engine, spec, project))
  try {
    await pause(3000)
    await typed(window, beside ? `DROVER_TAB=${beside.token} ${spec.word}` : (spec.typed ?? spec.word))
    await settled(window, spec.dialogs ?? [], 12000, 60000)
    window.shown('ready')
    await turns(engine, spec, window, result)
  } finally {
    result.queries = window.queries
    result.reports = window.reports
    result.requests = fake.requests
    if (beside) {
      result.hookAtTheEnd = engine.state(MIRROR)
      beside.window.close()
      say(`kill of the second tab: ${engine.run(['kill', MIRROR]).code}`)
    }
    window.close()
    say(`kill: ${engine.run(['kill', spec.tab]).code}, stop: ${engine.run(['stop']).code}`)
    for (const words of spec.after ?? []) {
      const done = engine.run(words)
      say(`${words.join(' ')}: ${done.code} ${done.out.trim()} ${done.err}`)
    }
    spec.inspect?.(home)
  }
  summary.push(result)
  say(`result ${JSON.stringify(result, null, 1)}`)
}

const base = () => `http://127.0.0.1:${fake.port}`
const bin = (name) => (WINDOWS ? join(PREFIXES, name) : join(PREFIXES, name, 'bin'))

const ENTER_DIALOGS = [
  [/trust/i, '\r'],
  [/text style|choose.{0,20}theme|select.{0,20}theme/i, '\r'],
  [/press enter to continue|press enter/i, '\r'],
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

const claudeEnv = () => ({
  ANTHROPIC_BASE_URL: base(),
  ANTHROPIC_AUTH_TOKEN: KEY,
  CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC: '1',
  DISABLE_AUTOUPDATER: '1',
  DISABLE_TELEMETRY: '1',
  DISABLE_ERROR_REPORTING: '1'
})

function opencodeHome(home, project) {
  const config = {
    $schema: 'https://opencode.ai/config.json',
    model: `proof/${MODEL}`,
    update: 'disable',
    providers: {
      proof: {
        name: 'Proof',
        package: '@opencode/ai/providers/anthropic-compatible',
        settings: { baseURL: `${base()}/v1`, apiKey: KEY },
        models: { [MODEL]: { name: 'Proof model', capabilities: { tools: true }, limit: { context: 200000, output: 8192 } } }
      }
    },
    permissions: [
      { action: 'edit', resource: '*', effect: 'ask' },
      { action: 'shell', resource: '*', effect: 'ask' }
    ]
  }
  writeFileSync(join(project, 'opencode.json'), JSON.stringify(config, null, 2))
}

function codexHome(home, project) {
  const folder = join(home, '.codex')
  mkdirSync(folder, { recursive: true })
  const config = [
    `model = "${MODEL}"`,
    'model_provider = "proof"',
    'approval_policy = "on-request"',
    'sandbox_mode = "read-only"',
    'check_for_update_on_startup = false',
    '',
    '[model_providers.proof]',
    'name = "Proof"',
    `base_url = "${base()}/v1"`,
    'wire_api = "responses"',
    'env_key = "PROOF_KEY"',
    'requires_openai_auth = false',
    '',
    `[projects.${JSON.stringify(project)}]`,
    'trust_level = "trusted"',
    ''
  ]
  writeFileSync(join(folder, 'config.toml'), config.join('\n'))
}

function qwenHome(home) {
  const folder = join(home, '.qwen')
  mkdirSync(folder, { recursive: true })
  const settings = {
    security: { auth: { selectedType: 'openai' } },
    general: { disableAutoUpdate: true, disableUpdateNag: true },
    privacy: { usageStatisticsEnabled: false },
    telemetry: { enabled: false },
    selectedAuthType: 'openai'
  }
  writeFileSync(join(folder, 'settings.json'), JSON.stringify(settings, null, 2))
}

const qwenEnv = () => ({ OPENAI_API_KEY: KEY, OPENAI_BASE_URL: `${base()}/v1`, OPENAI_MODEL: MODEL, QWEN_CODE_NO_RELAUNCH: 'true' })

const copilotEnv = (home) => ({
  COPILOT_OFFLINE: 'true',
  COPILOT_PROVIDER_BASE_URL: `${base()}/v1`,
  COPILOT_PROVIDER_TYPE: 'openai',
  COPILOT_PROVIDER_API_KEY: KEY,
  COPILOT_MODEL: MODEL,
  COPILOT_HOME: join(home, '.copilot'),
  COPILOT_AUTO_UPDATE: 'false'
})

function copilotHome(home) {
  mkdirSync(join(home, '.copilot'), { recursive: true })
}

function hookShown(home) {
  const file = join(home, '.copilot', 'hooks', 'drover.json')
  say(`hook file ${existsSync(file) ? `present:\n${readFileSync(file, 'utf8').replaceAll(home, '<home>').replaceAll(ENGINE, '<engine>')}` : 'absent'}`)
}

function specs() {
  const tab = 'drv_proof_bash_1'
  return [
    { label: 'claude', title: 'Claude Code typed in a tab', word: 'claude', tab, folders: [bin('claude')], prepare: claudeHome, env: claudeEnv, dialogs: ENTER_DIALOGS, leave: '/exit' },
    { label: 'opencode', title: 'OpenCode 2 typed in a tab', word: 'opencode', tab, folders: [bin('opencode')], prepare: opencodeHome },
    { label: 'codex', title: 'Codex typed in a tab', word: 'codex', tab, folders: [bin('codex')], prepare: codexHome, env: () => ({ PROOF_KEY: KEY }), dialogs: ENTER_DIALOGS, leave: '/quit' },
    { label: 'qwen', title: 'Qwen Code typed in a tab', word: 'qwen', typed: 'qwen --approval-mode default', tab, folders: [bin('qwen')], prepare: qwenHome, env: qwenEnv, dialogs: ENTER_DIALOGS, leave: '/quit' },
    {
      label: 'copilot',
      title: 'Copilot CLI typed in a tab, with the hook the engine installs',
      word: 'copilot',
      tab,
      folders: [bin('copilot')],
      prepare: copilotHome,
      env: copilotEnv,
      dialogs: ENTER_DIALOGS,
      before: [['hooks', 'status'], ['hooks', 'install', 'copilot'], ['hooks', 'install', 'copilot'], ['hooks', 'status']],
      after: [['hooks', 'remove', 'copilot'], ['hooks', 'status']],
      inspect: hookShown,
      mirror: true,
      leave: '/exit'
    },
    {
      label: 'copilot-bare',
      title: 'Copilot CLI typed in a tab, without a hook',
      word: 'copilot',
      tab,
      folders: [bin('copilot')],
      prepare: copilotHome,
      env: copilotEnv,
      dialogs: ENTER_DIALOGS,
      leave: '/exit'
    }
  ]
}

async function main() {
  const server = await listening()
  for (const spec of specs()) {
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
