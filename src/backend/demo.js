import { i18n, resolveLocale } from '../i18n'
import { textToBytes } from '../shared/bytes'
import { DEFAULT_SETTINGS } from '../shared/settings'
import { ESC, createMockBackend, inState, keysOf, machine, tab } from './mock'

const USER = 'demo'
const REPLY_AFTER_MS = 1400
const REPLIES = ['reply1', 'reply2', 'reply3']
const REPLY_HOOK = { agent: 'claude', standing: 'installed', file: '~/.claude/skills/drover-essai/.claude-plugin/plugin.json' }
const YES = ['yes', 'y', 'oui', 'o']
const NO = ['no', 'n', 'non']
const CHOICES = { 1: 'yes', 2: 'no' }
const ERASE = ['\x7f', '\b']
const INTERRUPT = '\x03'
const STATE_REPORT = '\x1b]7501;demo\x07'
const RESET = '\x1bc'
const PROMPT = '❯ '
const SHELL_PROMPT = '$ '
const PROMPT_INDENT = '  '
const BOX_EDGE = '  ┃'
const BOX_PREFIX = `${BOX_EDGE}  `
const BOX_MARGIN = 5
const ROWS_AROUND_INPUT = 6
const DOT = '\x1b[32m●\x1b[0m '
const DOT_COLUMNS = 2
const BREAKABLE_SPACE = / (?![?:!;])/
const OPENINGS = {
  shop: (say) => [DOT + say('shop'), ''],
  api: (say) => [DOT + say('apiTests'), '', DOT + say('apiAsk'), `  ${say('apiChoices')}`, ''],
  search: (say) => [DOT + say('search'), ''],
  night: (say) => [DOT + say('night'), '']
}

function dimmed(text) {
  return `\x1b[38;5;244m${text}\x1b[0m`
}

function wrapped(line, cols) {
  const mark = line.startsWith(DOT) ? DOT : ''
  const width = cols - (mark ? DOT_COLUMNS : 0)
  const [first, ...words] = line.slice(mark.length).split(BREAKABLE_SPACE)
  const rows = [first]
  for (const word of words) {
    const longer = `${rows.at(-1)} ${word}`
    if (longer.length <= width) {
      rows[rows.length - 1] = longer
    } else {
      rows.push(word)
    }
  }
  return mark + rows.join(mark ? '\r\n  ' : '\r\n')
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

function demoWorld(settings) {
  const locale = resolveLocale(settings.language)
  const named = (key) => say(key, {}, { locale })
  const session = (name, tabs) => ({ name, label: name, tabs })
  const scene = (id, item) => ({ ...item, scene: id })
  const shop = named('sessions.shop')
  const api = named('sessions.api')
  const search = named('sessions.search')
  const night = named('sessions.night')
  return {
    settings: { ...DEFAULT_SETTINGS, ...settings },
    machines: [
      machine('m1', named('machines.dev'), 'dev.example.test', USER),
      machine('m2', named('machines.staging'), 'staging.example.test', USER),
      machine('m3', named('machines.build'), 'build.example.test', USER)
    ],
    sessions: {
      m1: [
        session(shop, [scene('shop', inState('working', '', 1000, tab(shop, 'claude', 1, 4))), tab(shop, 'bash', 2, 300)]),
        session(api, [scene('api', inState('waiting', 'question', 1001, tab(api, 'claude', 1, 40)))])
      ],
      m2: [session(search, [scene('search', inState('done', '', 1002, tab(search, 'opencode', 1, 200)))])],
      m3: [session(night, [scene('night', inState('working', '', 1003, tab(night, 'claude', 1, 2)))])]
    }
  }
}

function createTerminals(sessions) {
  const scenes = new Map()
  let opened = 0
  let stamp = 2000

  const everySession = () => Object.values(sessions).flat()
  const tabOf = (scene) => everySession().flatMap((session) => session.tabs).find((item) => item.scene === scene.id)
  const stateOf = (scene) => tabOf(scene)?.state?.name

  function sceneOf(item) {
    item.scene ??= `tab-${(opened += 1)}`
    if (!scenes.has(item.scene)) {
      const lines = OPENINGS[item.scene]?.(say) ?? []
      scenes.set(item.scene, { id: item.scene, kind: item.kind, shell: item.kind === 'bash', lines, input: '', replies: 0, timer: null, view: null })
    }
    return scenes.get(item.scene)
  }

  function write(scene, text) {
    scene.view?.handlers.onData(textToBytes(text))
  }

  function footerOf(scene, prefix) {
    const session = everySession().find((item) => item.tabs.some((other) => other.scene === scene.id))
    return session ? `${prefix}${say('footer', { name: session.label })}`.slice(0, scene.view.cols - 1) : ''
  }

  function typedRows(scene, prompt) {
    const rows = promptRows(scene.view, scene.input, prompt)
    return {
      lines: rows.map((row, index) => `${index ? PROMPT_INDENT : prompt}${row}`),
      column: prompt.length + [...rows.at(-1)].length
    }
  }

  function shellArea(scene) {
    const { lines, column } = typedRows(scene, SHELL_PROMPT)
    return { text: lines.join('\r\n') + cursorTo(0, column), up: lines.length - 1 }
  }

  function claudeArea(scene) {
    const rule = dimmed('─'.repeat(scene.view.cols))
    const { lines, column } = typedRows(scene, PROMPT)
    const drawn = [rule, ...lines, rule, dimmed(footerOf(scene, PROMPT_INDENT))]
    return { text: drawn.join('\r\n') + cursorTo(2, column), up: lines.length }
  }

  function opencodeArea(scene) {
    const rows = promptRows(scene.view, scene.input, BOX_PREFIX)
    const drawn = [
      BOX_EDGE,
      ...rows.map((row) => `${BOX_PREFIX}${row}`),
      BOX_EDGE,
      dimmed(footerOf(scene, BOX_PREFIX)),
      `  ╹${'▀'.repeat(Math.max(3, scene.view.cols - BOX_MARGIN))}`
    ]
    return { text: drawn.join('\r\n') + cursorTo(3, BOX_PREFIX.length + [...rows.at(-1)].length), up: rows.length }
  }

  function promptArea(scene) {
    if (scene.shell) {
      return shellArea(scene)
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
    write(scene, RESET + below(scene, scene.lines))
  }

  function print(scene, ...lines) {
    scene.lines.push(...lines)
    if (scene.view) {
      replaceArea(scene, lines)
    }
  }

  function setState(scene, name) {
    const item = tabOf(scene)
    if (item) {
      stamp += 1
      item.state = name ? { name, kind: null, since: stamp } : null
      write(scene, STATE_REPORT)
    }
  }

  function answer(scene, reply) {
    clearTimeout(scene.timer)
    setState(scene, 'working')
    scene.timer = setTimeout(() => {
      scene.said = say(reply)
      print(scene, DOT + scene.said, '')
      setState(scene, 'done')
    }, REPLY_AFTER_MS)
  }

  function decide(scene, reply, said = reply === 'yes' ? '1' : '2') {
    scene.input = ''
    print(scene, PROMPT + said, '')
    answer(scene, reply)
  }

  function interrupt(scene) {
    clearTimeout(scene.timer)
    scene.input = ''
    print(scene, say('interrupted'), '')
    setState(scene, null)
  }

  function enter(scene) {
    const said = scene.input.trim()
    const word = said.toLowerCase()
    const asked = stateOf(scene) === 'waiting'
    scene.input = ''
    if (scene.shell) {
      print(scene, SHELL_PROMPT + said, say('shell'))
    } else if (asked && (word === '' || YES.includes(word))) {
      decide(scene, 'yes', said || '1')
    } else if (asked && NO.includes(word)) {
      decide(scene, 'no', said)
    } else if (said) {
      print(scene, PROMPT + said, '')
      answer(scene, REPLIES[scene.replies % REPLIES.length])
      scene.replies += 1
    } else {
      scene.stale = true
    }
  }

  function escape(scene) {
    const state = stateOf(scene)
    if (state === 'waiting') {
      decide(scene, 'no')
    } else if (state === 'working') {
      interrupt(scene)
    }
  }

  function cancel(scene) {
    if (stateOf(scene) === 'working') {
      interrupt(scene)
      return
    }
    if (scene.shell) {
      const typed = `${SHELL_PROMPT}${scene.input}^C`
      scene.input = ''
      print(scene, typed)
      return
    }
    scene.input = ''
    scene.stale = true
  }

  function type(scene, key) {
    if (scene.input === '' && Object.hasOwn(CHOICES, key) && stateOf(scene) === 'waiting') {
      decide(scene, CHOICES[key])
      return
    }
    scene.input += key
    scene.stale = true
  }

  function press(scene, key) {
    if (key === '\r') {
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
        keysOf(decoder.decode(bytes, { stream: true })).forEach((key) => press(scene, key))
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

  return { terminalOpen, tabReply }
}

export function createDemoBackend(settings, device) {
  const world = demoWorld(settings)
  const mock = createMockBackend('', world)
  return {
    ...mock,
    keyStatus: async () => ({ ...(await mock.keyStatus()), publicKey: null, installCommand: null }),
    ...device,
    async voiceGet() {
      const state = await device.voiceGet()
      return state.choices.includes('device') ? state : { ...state, transcriber: 'off' }
    },
    async speechGet() {
      const state = await device.speechGet()
      return state.voice === 'device' ? state : { ...state, voice: 'off' }
    },
    hooksList: async () => ({ engine: 'ready', refused: null, replies: true, hooks: [{ ...REPLY_HOOK }] }),
    openLink: () => Promise.reject({ code: 'demo', message: 'demo' }),
    ...createTerminals(world.sessions)
  }
}
