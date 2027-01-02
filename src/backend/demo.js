import { i18n, resolveLocale } from '../i18n'
import { textToBytes } from '../shared/bytes'
import { DOCS_FINISHED_SINCE } from '../shared/demoKept'
import { DEFAULT_SETTINGS } from '../shared/settings'
import { CLAUDE_MARK, DOT, RAIL, createScenes } from './demoScenes'
import { ESC, VOICE_ADDRESS, createMockBackend, inState, keysOf, machine, tab } from './mock'

const REPLY_AFTER_MS = 1400
const REPLIES = ['reply1', 'reply2', 'reply3']
const MENU_KEYS = ['yes', 'always', 'no']
const MENU_ANSWERS = ['yes', 'yes', 'no']
const AGENT_COMMANDS = ['claude', 'opencode']
const SHELL_OUTPUT = {
  ls: ['README.md  package.json  src  tests'],
  'git status': ['On branch main', 'nothing to commit, working tree clean']
}
const LAPTOP = 'm5'
const ERASE = ['\x7f', '\b']
const INTERRUPT = '\x03'
const ARROWS = new RegExp(`(${ESC}(?:\\[|O)[AB])`)
const COLOUR_CODES = new RegExp(`${ESC}\\[[0-9;]*m`, 'g')
const GREY = '38;5;244'
const ORANGE = '38;5;208'
const STATE_REPORT = '\x1b]7501;demo\x07'
const RESET = '\x1bc'
const LINUX_HOME = /^\/home\/[^/]+/
const WINDOWS_HOME = 'C:\\Users\\camille'
const PROMPT_INDENT = '  '
const BOX_EDGE = '  ┃'
const BOX_PREFIX = RAIL
const BOX_MARGIN = 5
const ROWS_AROUND_INPUT = 6
const BREAKABLE_SPACE = / (?![?:!;])/

function coloured(text, colour) {
  return colour && text ? `\x1b[${colour}m${text}\x1b[0m` : text
}

function dimmed(text) {
  return coloured(text, GREY)
}

function columnsOf(mark) {
  return [...mark.replace(COLOUR_CODES, '')].length
}

function wrapped(line, cols) {
  const [mark, text, colour] = Array.isArray(line) ? line : ['', line]
  const indent = mark === RAIL ? mark : ' '.repeat(columnsOf(mark))
  const width = cols - columnsOf(mark)
  const [first, ...words] = text.split(BREAKABLE_SPACE)
  const rows = [first]
  for (const word of words) {
    const longer = `${rows.at(-1)} ${word}`
    if (longer.length <= width) {
      rows[rows.length - 1] = longer
    } else {
      rows.push(word)
    }
  }
  return rows.map((row, index) => `${index ? indent : mark}${coloured(row, colour)}`).join('\r\n')
}

function spokenIn(lines) {
  return lines.findLast((line) => line[0] === DOT)?.[1] ?? null
}

function inputRows(input, width) {
  const rows = []
  let left = [...input]
  while (left.length > width) {
    const space = left.lastIndexOf(' ', width - 1)
    const cut = space > 0 ? space + 1 : width
    rows.push(left.slice(0, cut).join(''))
    left = left.slice(cut)
  }
  return [...rows, left.join('')]
}

function promptRows(view, input, prefix) {
  const rows = inputRows(input, Math.max(1, view.cols - prefix.length - 1))
  return rows.slice(-Math.max(1, view.rows - ROWS_AROUND_INPUT))
}

function cursorTo(up, column = 0) {
  return `${up ? `\x1b[${up}A` : ''}\r${column ? `\x1b[${column}C` : ''}`
}

function say(key, named = {}, options = {}) {
  return i18n.global.t(`demo.${key}`, named, options)
}

function demoVoiceState(real, phone) {
  const transcriber = phone ? real.transcriber : 'server'
  const server = transcriber === 'server'
  return { transcriber, choices: [...real.choices], address: server ? VOICE_ADDRESS : '', model: '', hasKey: server, refused: false }
}

function demoWorld(settings, voice) {
  const locale = resolveLocale(settings.language)
  const named = (key) => say(key, {}, { locale })
  const machines = [
    machine('m1', named('machines.dev'), 'dev.example.test', 'dev'),
    machine('m2', named('machines.staging'), 'staging.example.test', 'deploy'),
    machine('m3', named('machines.build'), 'build.example.test', 'ci'),
    machine('m4', named('machines.office'), 'windows-office.example.test', 'camille'),
    machine(LAPTOP, named('machines.laptop'), 'laptop.example.test', 'camille')
  ]
  const session = (name, tabs) => ({ name, label: named(`sessions.${name}`), tabs })
  const opened = (scene, name, kind, index, directory) => ({ ...tab(name, kind, index, 60, directory), scene })
  const claude = (name, directory) => opened(name, name, 'claude', 1, directory)
  const opencode = (name, directory) => opened(name, name, 'opencode', 1, directory)
  const shell = (scene, name, index, directory) => opened(scene, name, 'bash', index, directory)
  return {
    settings: { ...DEFAULT_SETTINGS, ...settings },
    voice,
    engines: machines.map((item) => item.host).filter((host) => !host.startsWith('staging')),
    machines,
    sessions: {
      m1: [
        session('shop', [inState('working', '', 1000, claude('shop', '/home/dev/shop')), { ...shell('logs', 'shop', 2, '/home/dev/shop'), title: 'logs' }]),
        session('api', [inState('waiting', 'permission', 1001, claude('api', '/home/dev/api')), shell('api-shell', 'api', 2, '/home/dev/api')]),
        session('docs', [inState('done', '', DOCS_FINISHED_SINCE, opencode('docs', '/home/dev/docs'))]),
        { ...session('notes', [shell('notes', 'notes', 1, '/home/dev/notes')]), hidden: true }
      ],
      m2: [
        session('search', [inState('done', '', 1003, opencode('search', '/home/deploy/search'))]),
        session('release', [inState('failed', '', 1004, claude('release', '/home/deploy/release')), shell('release-shell', 'release', 2, '/home/deploy/release')])
      ],
      m3: [
        session('nightly', [inState('working', '', 1005, claude('nightly', '/home/ci/nightly'))]),
        session('packages', [shell('packages', 'packages', 1, '/home/ci/packages')])
      ],
      m4: [
        session('invoices', [claude('invoices', WINDOWS_HOME), shell('invoices-shell', 'invoices', 2, WINDOWS_HOME)]),
        session('reports', [shell('reports', 'reports', 1, WINDOWS_HOME)])
      ],
      [LAPTOP]: [session('website', [opencode('website', '/home/camille/website'), shell('website-shell', 'website', 2, '/home/camille/website')])]
    }
  }
}

function createTerminals({ machines, sessions }) {
  const scenes = new Map()
  const timers = new Map()
  let opened = 0
  let stamp = 2000

  const everySession = () => Object.values(sessions).flat()
  const everyTab = () => everySession().flatMap((session) => session.tabs)
  const tabOf = (scene) => everyTab().find((item) => item.scene === scene.id)
  const stateOf = (scene) => tabOf(scene)?.state?.name
  const asks = (scene) => Boolean(scene.ask) && stateOf(scene) === 'waiting'

  function hold(id, delay, job) {
    clearTimeout(timers.get(id))
    timers.set(id, setTimeout(job, delay))
  }

  function drop(id) {
    clearTimeout(timers.get(id))
  }

  function sceneOf(item) {
    item.scene ??= `tab-${(opened += 1)}`
    if (!scenes.has(item.scene)) {
      const { lines = [], ask = null } = createScenes(say)[item.scene] ?? {}
      scenes.set(item.scene, { id: item.scene, kind: item.kind, shell: item.kind === 'bash', lines: [...lines], ask, choice: 0, input: '', replies: 0, view: null })
    }
    return scenes.get(item.scene)
  }

  function write(scene, text) {
    scene.view?.handlers.onData(textToBytes(text))
  }

  function hostOf(scene) {
    const holds = ([, list]) => list.some((session) => session.tabs.some((item) => item.scene === scene.id))
    const [machineId] = Object.entries(sessions).find(holds) ?? []
    return machines.find((item) => item.id === machineId)?.host ?? ''
  }

  function shellPrompt(scene) {
    if (hostOf(scene).startsWith('windows')) {
      return `PS ${WINDOWS_HOME}> `
    }
    return `${(tabOf(scene)?.directory ?? '~').replace(LINUX_HOME, '~')} $ `
  }

  function typedRows(scene, prompt) {
    const rows = promptRows(scene.view, scene.input, prompt)
    return {
      lines: rows.map((row, index) => `${index ? PROMPT_INDENT : prompt}${row}`),
      column: prompt.length + [...rows.at(-1)].length
    }
  }

  function shellArea(scene) {
    const { lines, column } = typedRows(scene, shellPrompt(scene))
    return { text: lines.join('\r\n') + cursorTo(0, column), up: lines.length - 1 }
  }

  function menuArea(scene) {
    const { cols } = scene.view
    const fitted = (text) => text.slice(0, cols - 1)
    const options = MENU_KEYS.map((key, index) => fitted(`${index === scene.choice ? ' ❯ ' : '   '}${index + 1}. ${say(`menu.${key}`)}`))
    const drawn = [
      dimmed('─'.repeat(cols)),
      fitted(` ${scene.ask.command}`),
      '',
      fitted(` ${say('menu.question')}`),
      ...options,
      '',
      dimmed(fitted(` ${say('menu.cancel')}`))
    ]
    return { text: drawn.join('\r\n'), up: drawn.length - 1 }
  }

  function workingRows(scene) {
    if (stateOf(scene) !== 'working') {
      return []
    }
    const row = coloured(`✻ ${say('working')}`.slice(0, scene.view.cols - 1), ORANGE)
    return scene.lines.at(-1) === '' ? [row] : ['', row]
  }

  function claudeArea(scene) {
    const { cols } = scene.view
    const rule = dimmed('─'.repeat(cols))
    const above = workingRows(scene)
    const { lines, column } = typedRows(scene, CLAUDE_MARK)
    const drawn = [...above, rule, ...lines, rule, dimmed(`${PROMPT_INDENT}${say('shortcuts')}`.slice(0, cols - 1))]
    return { text: drawn.join('\r\n') + cursorTo(2, column), up: above.length + lines.length }
  }

  function opencodeArea(scene) {
    const rows = promptRows(scene.view, scene.input, BOX_PREFIX)
    const drawn = [
      BOX_EDGE,
      ...rows.map((row) => `${BOX_PREFIX}${row}`),
      BOX_EDGE,
      dimmed(`${BOX_PREFIX}${say('model')}`.slice(0, scene.view.cols - 1)),
      dimmed(`  ╹${'▀'.repeat(Math.max(3, scene.view.cols - BOX_MARGIN))}`)
    ]
    return { text: drawn.join('\r\n') + cursorTo(3, BOX_PREFIX.length + [...rows.at(-1)].length), up: rows.length }
  }

  function promptArea(scene) {
    if (scene.shell) {
      return shellArea(scene)
    }
    if (asks(scene)) {
      return menuArea(scene)
    }
    return scene.kind === 'opencode' ? opencodeArea(scene) : claudeArea(scene)
  }

  function below(scene, lines) {
    const drawn = promptArea(scene)
    scene.view.up = drawn.up
    scene.stale = false
    return lines.map((line) => `${wrapped(line, scene.view.cols)}\r\n`).join('') + drawn.text
  }

  function replaceArea(scene, lines) {
    write(scene, `${cursorTo(scene.view.up)}\x1b[J${below(scene, lines)}`)
  }

  function redraw(scene) {
    if (scene.view && scene.stale) {
      replaceArea(scene, [])
    }
  }

  function paint(scene) {
    if (scene.view) {
      write(scene, RESET + below(scene, scene.lines))
    }
  }

  function print(scene, ...lines) {
    scene.lines.push(...lines)
    if (scene.view) {
      replaceArea(scene, lines)
    }
  }

  function setState(scene, name, kind = null) {
    const item = tabOf(scene)
    if (item) {
      stamp += 1
      item.state = name ? { name, kind, since: stamp } : null
      write(scene, STATE_REPORT)
      scene.stale = true
      redraw(scene)
    }
  }

  function tell(scene, lines) {
    scene.said = spokenIn(lines) ?? scene.said
    print(scene, ...lines)
  }

  function answer(scene, lines) {
    setState(scene, 'working')
    hold(scene.id, REPLY_AFTER_MS, () => {
      tell(scene, lines)
      setState(scene, 'done')
    })
  }

  function happen(item) {
    const scene = sceneOf(item)
    const { later } = createScenes(say)[scene.id]
    if (!tabOf(scene)) {
      return
    }
    if (later.ask) {
      Object.assign(scene, { ask: later.ask, choice: 0, input: '' })
    }
    tell(scene, later.lines)
    setState(scene, later.state, later.kind)
  }

  function decide(scene, reply) {
    const lines = scene.ask[reply]
    Object.assign(scene, { ask: null, input: '' })
    answer(scene, lines)
  }

  function choose(scene, key) {
    if (key === '\r') {
      decide(scene, MENU_ANSWERS[scene.choice])
    } else if (key === ESC || key === INTERRUPT) {
      decide(scene, 'no')
    } else if (MENU_ANSWERS[Number(key) - 1]) {
      decide(scene, MENU_ANSWERS[Number(key) - 1])
    }
  }

  function move(scene, step) {
    if (asks(scene)) {
      scene.choice = Math.min(MENU_KEYS.length - 1, Math.max(0, scene.choice + step))
      scene.stale = true
    }
  }

  function interrupt(scene) {
    drop(scene.id)
    scene.input = ''
    print(scene, say('interrupted'), '')
    setState(scene, null)
  }

  function start(scene, agent) {
    const item = tabOf(scene)
    if (!item) {
      return
    }
    item.kind = agent
    Object.assign(scene, { kind: agent, shell: false, lines: [] })
    write(scene, STATE_REPORT)
    paint(scene)
  }

  function run(scene, command) {
    if (AGENT_COMMANDS.includes(command)) {
      start(scene, command)
      return
    }
    const output = Object.hasOwn(SHELL_OUTPUT, command) ? SHELL_OUTPUT[command] : [say('shell')]
    print(scene, `${shellPrompt(scene)}${command}`, ...(command ? output : []))
  }

  function enter(scene) {
    const said = scene.input.trim()
    scene.input = ''
    if (scene.shell) {
      run(scene, said)
    } else if (said) {
      print(scene, [scene.kind === 'opencode' ? RAIL : CLAUDE_MARK, said], '')
      answer(scene, [[DOT, say(REPLIES[scene.replies % REPLIES.length])], ''])
      scene.replies += 1
    } else {
      scene.stale = true
    }
  }

  function escape(scene) {
    if (stateOf(scene) === 'working') {
      interrupt(scene)
    }
  }

  function cancel(scene) {
    if (stateOf(scene) === 'working') {
      interrupt(scene)
      return
    }
    if (scene.shell) {
      const typed = `${shellPrompt(scene)}${scene.input}^C`
      scene.input = ''
      print(scene, typed)
      return
    }
    scene.input = ''
    scene.stale = true
  }

  function type(scene, key) {
    scene.input += key
    scene.stale = true
  }

  function press(scene, key) {
    if (asks(scene)) {
      choose(scene, key)
    } else if (key === '\r') {
      enter(scene)
    } else if (key === ESC) {
      escape(scene)
    } else if (key === INTERRUPT) {
      cancel(scene)
    } else if (ERASE.includes(key)) {
      scene.input = [...scene.input].slice(0, -1).join('')
      scene.stale = true
    } else if (key >= ' ') {
      type(scene, key)
    }
  }

  function receive(scene, text) {
    text.split(ARROWS).forEach((part, index) => {
      if (index % 2) {
        move(scene, part.endsWith('A') ? -1 : 1)
      } else {
        keysOf(part).forEach((key) => press(scene, key))
      }
    })
  }

  const named = (machineId, tmuxName) => (sessions[machineId] || []).flatMap((session) => session.tabs).find((found) => found.tmuxName === tmuxName)

  async function tabReply(machineId, tmuxName, action) {
    const item = named(machineId, tmuxName)
    const scene = item && sceneOf(item)
    const said = action === 'take' ? (scene?.said ?? null) : null
    if (scene) {
      scene.said = null
    }
    return said
  }

  async function terminalOpen(machineId, tmuxName, cols, rows, handlers) {
    const item = named(machineId, tmuxName)
    if (!item) {
      throw { code: 'invalid_name', message: 'invalid_name' }
    }
    const scene = sceneOf(item)
    const view = { handlers, cols, rows, up: 0 }
    const decoder = new TextDecoder()
    scene.view = view
    paint(scene)
    return {
      async write(bytes) {
        receive(scene, decoder.decode(bytes, { stream: true }))
        redraw(scene)
      },
      async resize(nextCols, nextRows) {
        if (nextCols !== view.cols || nextRows !== view.rows) {
          view.cols = nextCols
          view.rows = nextRows
          if (scene.view === view) {
            paint(scene)
          }
        }
      },
      async close() {
        if (scene.view === view) {
          scene.view = null
        }
      }
    }
  }

  const scripts = createScenes(say)
  everyTab()
    .filter((item) => scripts[item.scene]?.later)
    .forEach((item) => hold(item.scene, scripts[item.scene].later.after, () => happen(item)))

  return { terminalOpen, tabReply }
}

function sleepingLaptop(mock, terminalOpen) {
  let listed = false
  let awake = false
  const asleep = (machineId) => machineId === LAPTOP && listed && !awake
  const silent = () => Promise.reject({ code: 'timeout', message: 'timeout' })
  return {
    async sessionsList(machineId) {
      if (asleep(machineId)) {
        return silent()
      }
      const answer = await mock.sessionsList(machineId)
      listed ||= machineId === LAPTOP
      return answer
    },
    terminalOpen: (machineId, ...asked) => (asleep(machineId) ? silent() : terminalOpen(machineId, ...asked)),
    async machineReconnect(machineId) {
      await mock.machineReconnect(machineId)
      awake ||= machineId === LAPTOP
    }
  }
}

function demoVoice(mock, device, real, seeded) {
  let chosen = seeded
  const pick = () => (real.transcriber === 'device' && chosen === 'device' ? device : mock)
  let used = pick()
  const starting =
    (name) =>
    (...asked) => {
      used = pick()
      return used[name](...asked)
    }
  const ongoing =
    (name) =>
    (...asked) =>
      used[name](...asked)
  return {
    async voiceChoose(transcriber) {
      const state = await mock.voiceChoose(transcriber)
      chosen = state.transcriber
      return state
    },
    dictate: starting('dictate'),
    dictationStop: ongoing('dictationStop'),
    dictationCancel: ongoing('dictationCancel'),
    listenFreely: starting('listenFreely'),
    listenFreelyStop: ongoing('listenFreelyStop'),
    listenFreelyHush: ongoing('listenFreelyHush')
  }
}

export function createDemoBackend({ system = '', ...settings }, device, real) {
  const phone = real.choices.includes('device')
  const voice = demoVoiceState(real, phone)
  const world = demoWorld(settings, voice)
  const mock = createMockBackend(`reply&outdated&latency=400${phone ? '&phone=lock&local=off' : ''}&system=${system}`, world)
  const { terminalOpen, tabReply } = createTerminals(world)
  return {
    ...mock,
    ...device,
    ...demoVoice(mock, device, real, voice.transcriber),
    openLink: () => Promise.reject({ code: 'demo', message: 'demo' }),
    tabReply,
    ...sleepingLaptop(mock, terminalOpen)
  }
}
