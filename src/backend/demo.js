import { i18n, resolveLocale } from '../i18n'
import { textToBytes } from '../shared/bytes'
import { DEFAULT_SETTINGS } from '../shared/settings'
import { createMockBackend, inState, machine, tab } from './mock'

const USER = 'demo'
const REPLY_AFTER_MS = 1400
const REPLIES = ['reply1', 'reply2', 'reply3']
const YES = ['yes', 'y', 'oui', 'o']
const NO = ['no', 'n', 'non']
const CHOICES = { 1: 'yes', 2: 'no' }
const ESC = '\x1b'
const SEQUENCE = /^(?:\[[0-?]*[ -/]*[@-~]|O.|\x7f)/
const ERASE = ['\x7f', '\b']
const INTERRUPT = '\x03'
const STATE_REPORT = '\x1b]7501;demo\x07'
const RESET = '\x1bc'
const TO_RULE_ABOVE = '\x1b[1A\r\x1b[J'
const TO_PROMPT_ROW = '\x1b[2A'
const CLEAR_DOWN = '\r\x1b[J'
const PROMPT = '❯ '
const SHELL_PROMPT = '$ '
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

function keysOf(text) {
  return text.split(ESC).flatMap((part, index) => {
    if (index === 0) {
      return [...part]
    }
    const sequence = SEQUENCE.exec(part)
    return sequence ? [...part.slice(sequence[0].length)] : [ESC, ...part]
  })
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
      scenes.set(item.scene, { id: item.scene, shell: item.kind === 'bash', lines, input: '', replies: 0, timer: null, view: null })
    }
    return scenes.get(item.scene)
  }

  function write(scene, text) {
    scene.view?.handlers.onData(textToBytes(text))
  }

  function inputLine(scene) {
    const prompt = scene.shell ? SHELL_PROMPT : PROMPT
    const room = Math.max(1, scene.view.cols - prompt.length - 1)
    return `\r${prompt}${[...scene.input].slice(-room).join('')}\x1b[K`
  }

  function footerOf(scene) {
    const session = everySession().find((item) => item.tabs.some((other) => other.scene === scene.id))
    return session ? `  ${say('footer', { name: session.label })}`.slice(0, scene.view.cols - 1) : ''
  }

  function promptArea(scene) {
    if (scene.shell) {
      return inputLine(scene)
    }
    const rule = dimmed('─'.repeat(scene.view.cols))
    return `${rule}\r\n\r\n${rule}\r\n${dimmed(footerOf(scene))}${TO_PROMPT_ROW}${inputLine(scene)}`
  }

  function below(scene, lines) {
    return lines.map((line) => `${wrapped(line, scene.view.cols)}\r\n`).join('') + promptArea(scene)
  }

  function redraw(scene) {
    if (scene.view) {
      write(scene, inputLine(scene))
    }
  }

  function paint(scene) {
    write(scene, RESET + below(scene, scene.lines))
  }

  function print(scene, ...lines) {
    scene.lines.push(...lines)
    if (scene.view) {
      write(scene, (scene.shell ? CLEAR_DOWN : TO_RULE_ABOVE) + below(scene, lines))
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
      print(scene, DOT + say(reply), '')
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
      redraw(scene)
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
    redraw(scene)
  }

  function type(scene, key) {
    if (scene.input === '' && Object.hasOwn(CHOICES, key) && stateOf(scene) === 'waiting') {
      decide(scene, CHOICES[key])
      return
    }
    scene.input += key
    redraw(scene)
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
      redraw(scene)
    } else if (key >= ' ') {
      type(scene, key)
    }
  }

  return async function terminalOpen(machineId, tmuxName, cols, rows, handlers) {
    const item = (sessions[machineId] || []).flatMap((session) => session.tabs).find((found) => found.tmuxName === tmuxName)
    if (!item) {
      throw { code: 'invalid_name', message: 'invalid_name' }
    }
    const scene = sceneOf(item)
    const view = { handlers, cols }
    const decoder = new TextDecoder()
    scene.view = view
    paint(scene)
    return {
      async write(bytes) {
        keysOf(decoder.decode(bytes, { stream: true })).forEach((key) => press(scene, key))
      },
      async resize(nextCols) {
        if (nextCols !== view.cols) {
          view.cols = nextCols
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
}

export function createDemoBackend(settings) {
  const world = demoWorld(settings)
  const mock = createMockBackend('', world)
  return {
    ...mock,
    keyStatus: async () => ({ ...(await mock.keyStatus()), publicKey: null, installCommand: null }),
    dictates: () => false,
    dictate: async () => null,
    dictationStop: async () => {},
    dictationCancel: async () => {},
    openLink: () => Promise.reject({ code: 'demo', message: 'demo' }),
    terminalOpen: createTerminals(world.sessions)
  }
}
