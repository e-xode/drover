import { effectScope, nextTick, reactive, ref, shallowRef } from 'vue'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createAloud, REOPEN_MS } from '../../src/shared/aloud'
import { createPlayer } from '../../src/shared/player'
import { draftId } from '../../src/shared/prompt'
import { piecesOf } from '../../src/shared/spokenText'
import { useDictation } from '../../src/shared/useDictation'
import { PARTIAL_STALE_MS, useFreeListening } from '../../src/shared/useFreeListening'
import { useSend } from '../../src/shared/useSend'
import { SETTLE_MS, TAKE_AGAIN_MS, useSpokenReplies } from '../../src/shared/useSpokenReplies'
import { createVoiceOut } from '../../src/shared/voiceOut'

const ID = draftId('m1', 'tab-1')
const SPEAK_MS = 2000
const FETCH_MS = 100
const PHRASES = { waiting: 'Claude is waiting for your answer.', code: 'Code on screen.', table: 'Table on screen.', rest: 'The rest is on screen.' }
const READY = { engine: 'ready', replies: true, hooks: [{ agent: 'claude', standing: 'installed' }] }
const scopes = []

const flush = () => vi.advanceTimersByTimeAsync(0)
const pass = (ms) => vi.advanceTimersByTimeAsync(ms)

function fakePane(events) {
  const pane = reactive({
    ready: true,
    attached: true,
    pasteBlocked: '',
    sendable: false,
    edits: () => 0,
    input: () => 'empty',
    preview: () => {},
    insert(text) {
      events.push(['insert', text])
      pane.sendable = true
      return true
    },
    submit() {
      events.push(['enter'])
      pane.sendable = false
      return true
    }
  })
  return pane
}

const HEADSET = { kind: 'headset', cancels: false, name: 'Example headset' }
const SPEAKERS = { kind: 'speakers', cancels: true, name: 'Example speakers' }

function setup({ voice = 'device', listed = READY, replies = ['I fixed it.'], refused = {}, kind = 'claude', interrupting = { on: false, checks: {} }, output = HEADSET, goesOn = true, watching = 'ready', speaks = null } = {}) {
  const events = []
  vi.stubGlobal('document', { visibilityState: 'visible', addEventListener: () => {}, removeEventListener: () => {} })
  const onScreen = ref(ID)
  const covered = ref(false)
  const chosen = ref(voice)
  const session = reactive({ tabs: [{ tmuxName: 'tab-1', kind, state: null }, { tmuxName: 'tab-2', kind: 'claude', state: null }] })
  const panes = ref({ 'tab-1': fakePane(events), 'tab-2': fakePane(events) })
  const opened = []
  const reports = []
  const aloud = createAloud()
  const mic = { open: false, slow: null }
  const voiceState = { sounding: false, end: () => {} }
  const answers = [...replies]
  const engine = { kept: null, slow: 0, failures: [], armFailures: [] }
  const listing = shallowRef({ state: 'ok' })
  const tabNamed = (name) => session.tabs.find((tab) => tab.tmuxName === name)
  const report = (key) => key && reports.push(key)
  const readings = []
  const noted = (outcome) => readings.push(outcome)
  const outputs = []
  const plugged = { output }
  const routes = []
  const readHold = async (name) => (tabNamed(name)?.state?.name === 'waiting' ? 'waiting' : '')

  const out = {
    async utterance(kindOfVoice, text, language) {
      events.push(['prepare', kindOfVoice, text, language])
      if (kindOfVoice === 'server') {
        await new Promise((resolve) => setTimeout(resolve, FETCH_MS))
        if (refused.fetch) {
          throw { code: refused.fetch }
        }
      }
      return {
        play: (started, onSpeakers) =>
          new Promise((resolve, reject) => {
            routes.push(onSpeakers)
            if (refused.play) {
              reject({ code: refused.play })
              return
            }
            events.push(['voice', text, mic.open])
            voiceState.sounding = true
            const done = () => {
              clearTimeout(timer)
              voiceState.sounding = false
              events.push(['quiet'])
              resolve()
            }
            const timer = setTimeout(done, SPEAK_MS)
            voiceState.end = done
          }),
        stop: async () => {
          events.push(['hushed'])
          voiceState.end()
        }
      }
    },
    cancel: async () => events.push(['cancel'])
  }

  const scope = effectScope()
  scopes.push(scope)
  const made = scope.run(() => {
    const dictation = useDictation({
      dictate: async () => '',
      halt: async () => {},
      drop: async () => {},
      shown: () => onScreen.value,
      readHold,
      reports: () => false,
      panes: () => panes.value,
      scope: () => 'api',
      tabs: () => session.tabs,
      idOf: (name) => draftId('m1', name),
      status: () => ({ state: 'ok' }),
      report
    })
    const { submit } = useSend({ readHold, reports: () => false, panes: () => panes.value, shown: () => onScreen.value, report })
    const free = useFreeListening({
      goesOn: () => goesOn,
      noted,
      listen: (said, options) => {
        const line = { said, watch: options?.watch }
        const ended = new Promise((resolve, reject) => Object.assign(line, { resolve, reject }))
        opened.push(line)
        if (line.watch && watching === 'refused') {
          events.push(['watch', 'refused'])
          return Promise.reject({ code: 'microphone_unavailable' })
        }
        mic.open = true
        events.push(line.watch ? ['watch', 'open', voiceState.sounding] : ['mic', 'open', voiceState.sounding])
        if (!line.watch || watching === 'ready') {
          said.ready()
        }
        return ended
      },
      halt: async () => {
        await mic.slow
        mic.open = false
        opened.at(-1)?.resolve('stopped')
        events.push(['mic', 'closed'])
      },
      hush: async () => {},
      play: async () => {},
      rest: async () => {},
      accept: dictation.accept,
      hear: dictation.hear,
      submit,
      abandon: dictation.abandon,
      typed: dictation.hasTyped,
      panes: () => panes.value,
      shown: () => onScreen.value,
      idOf: (name) => draftId('m1', name),
      kindOf: (name) => tabNamed(name)?.kind,
      waits: (name) => tabNamed(name)?.state?.name === 'waiting',
      muted: () => aloud.sounding.value,
      keptFor: dictation.keptFor,
      report
    })
    const spoken = useSpokenReplies({
      free,
      interrupting: () => interrupting,
      output: async () => {
        outputs.push(true)
        return plugged.output
      },
      noted,
      shown: () => (covered.value ? '' : onScreen.value),
      selected: () => onScreen.value,
      idOf: (name) => draftId('m1', name),
      tabNamed,
      attached: (name) => Boolean(panes.value[name]?.attached),
      listed: () => listing.value,
      speaker: () => chosen.value,
      reply: async (name, action) => {
        events.push(['reply', action, name])
        if (refused[action]) {
          throw { code: refused[action] }
        }
        if (action === 'off') {
          return null
        }
        const failure = (action === 'take' ? engine.failures : engine.armFailures).shift()
        const kept = !failure && action === 'take' ? engine.kept : null
        if (!failure) {
          engine.kept = null
        }
        if (action === 'take' && engine.slow) {
          await new Promise((resolve) => setTimeout(resolve, engine.slow))
        }
        if (failure) {
          throw { code: failure }
        }
        return kept
      },
      hooks: async () => listed,
      voice: speaks ? speaks(events, mic) : out,
      hold: aloud.hold,
      locale: () => 'en',
      phrases: () => PHRASES,
      report
    })
    return { free, spoken }
  })

  let since = 0
  async function state(name, tmuxName = 'tab-1') {
    since += 1
    tabNamed(tmuxName).state = { name, kind: null, since }
    listing.value = { state: 'ok' }
    await flush()
  }

  async function list(status = 'ok') {
    listing.value = { state: status }
    await flush()
  }

  async function finish(text = answers.shift() ?? null) {
    engine.kept = text
    await state('done')
  }

  async function turn(text) {
    await state('working')
    await finish(text)
  }

  const of = (name) => events.filter(([event]) => event === name)
  const said = () => opened.at(-1).said

  return { ...made, engine, events, of, state, list, finish, turn, said, opened, mic, onScreen, covered, chosen, panes, reports, readings, outputs, plugged, routes, scope, voiceState, aloud, tabNamed }
}

const takes = (world) => world.of('reply').filter(([, action]) => action === 'take').length
const spoken = (world) => world.of('voice').map(([, words]) => words)
const EVERY_RETRY_MS = TAKE_AGAIN_MS.reduce((total, delay) => total + delay, 0)

async function started(options) {
  const world = setup(options)
  world.free.start('tab-1')
  await flush()
  return world
}

beforeEach(() => vi.useFakeTimers())

afterEach(() => {
  scopes.splice(0).forEach((scope) => scope.stop())
  vi.useRealTimers()
  vi.unstubAllGlobals()
})

describe('the microphone while a voice speaks', () => {
  it('is closed before the voice starts, and opens again only after it ended', async () => {
    const world = await started()
    await world.turn()
    expect(world.of('voice')).toEqual([['voice', 'I fixed it.', false]])
    expect(world.spoken.speaking.value).toBe(true)
    await pass(SPEAK_MS - 1)
    expect(world.mic.open).toBe(false)
    await pass(1 + REOPEN_MS - 1)
    expect(world.mic.open).toBe(false)
    await pass(1)
    expect(world.mic.open).toBe(true)
    expect(world.of('mic').every(([, what, sounding]) => what === 'closed' || sounding === false)).toBe(true)
    expect(world.spoken.speaking.value).toBe(false)
  })

  it('has been closed by the core before a sound is made', async () => {
    const world = await started()
    let close
    world.mic.slow = new Promise((resolve) => (close = resolve))
    await world.turn()
    await pass(1000)
    expect(world.of('voice')).toEqual([])
    close()
    await flush()
    expect(world.of('voice')).toEqual([['voice', 'I fixed it.', false]])
  })

  it('never sends to the agent what is heard while the voice speaks, nor what the voice says', async () => {
    const world = await started({ voice: 'server' })
    const first = world.said()
    await world.turn()
    await pass(FETCH_MS)
    expect(world.voiceState.sounding).toBe(true)
    first.partial('I fixed')
    first.transcribing(true)
    first.transcribing(false)
    first.sentence('I fixed it.')
    await pass(SPEAK_MS + REOPEN_MS + 1000)
    first.sentence('I fixed it.')
    await pass(5000)
    expect(world.of('insert')).toEqual([])
    expect(world.of('enter')).toEqual([])
    expect(world.free.talking.value).toBe(false)
    expect(world.free.sending.value).toBe(false)
  })

  it('stays open while the sound of the server is fetched', async () => {
    const world = await started({ voice: 'server' })
    await world.turn()
    expect(world.mic.open).toBe(true)
    await pass(FETCH_MS)
    expect(world.mic.open).toBe(false)
  })

  it('stays closed while any other voice sounds', async () => {
    const world = await started()
    const release = world.aloud.hold()
    await flush()
    expect(world.mic.open).toBe(false)
    release()
    release()
    await pass(REOPEN_MS)
    expect(world.mic.open).toBe(true)
  })
})

describe('what stops the voice', () => {
  it('is a tap: the voice stops and the listening goes on', async () => {
    const world = await started()
    await world.turn()
    world.spoken.hush()
    await pass(REOPEN_MS)
    expect(world.of('hushed')).toHaveLength(1)
    expect(world.spoken.speaking.value).toBe(false)
    expect(world.free.awake.value).toBe('tab-1')
    expect(world.mic.open).toBe(true)
  })

  it('is another tab on screen, and nothing is spoken later for the tab that was away', async () => {
    const world = await started()
    await world.turn()
    world.onScreen.value = draftId('m1', 'tab-2')
    await flush()
    expect(world.of('hushed')).toHaveLength(1)
    await world.turn()
    world.onScreen.value = ID
    await pass(10_000)
    expect(world.of('voice')).toHaveLength(1)
    expect(takes(world)).toBe(2)
  })

  it('is the end of the listening, which also tells the engine', async () => {
    const world = await started()
    await world.turn()
    world.free.end()
    await flush()
    expect(world.of('hushed')).toHaveLength(1)
    expect(world.of('reply').at(-1)).toEqual(['reply', 'off', 'tab-1'])
  })

  it('is the pane going away', async () => {
    const world = await started()
    await world.turn()
    world.scope.stop()
    await flush()
    expect(world.of('hushed')).toHaveLength(1)
    expect(world.of('reply').at(-1)).toEqual(['reply', 'off', 'tab-1'])
  })

  it('is turning spoken replies off', async () => {
    const world = await started()
    await world.turn()
    world.chosen.value = 'off'
    await flush()
    expect(world.of('hushed')).toHaveLength(1)
    expect(world.of('reply').at(-1)).toEqual(['reply', 'off', 'tab-1'])
  })

  it('also stops a sound that is still being fetched', async () => {
    const world = await started({ voice: 'server' })
    await world.turn()
    world.onScreen.value = ''
    await pass(FETCH_MS * 3)
    expect(world.of('cancel')).toHaveLength(1)
    expect(world.of('voice')).toEqual([])
  })
})

describe('when the reply is asked and read', () => {
  it('arms on start, and again when the pane reconnects', async () => {
    const world = await started()
    expect(world.of('reply')).toEqual([['reply', 'arm', 'tab-1']])
    world.panes.value['tab-1'].attached = false
    await flush()
    world.panes.value['tab-1'].attached = true
    await flush()
    expect(world.of('reply')).toEqual([
      ['reply', 'arm', 'tab-1'],
      ['reply', 'arm', 'tab-1']
    ])
  })

  it('arms again when a new turn starts, in case the window was not attached yet', async () => {
    const world = await started()
    await world.state('working')
    expect(world.of('reply')).toEqual([
      ['reply', 'arm', 'tab-1'],
      ['reply', 'take', 'tab-1'],
      ['reply', 'arm', 'tab-1']
    ])
  })

  it('asks nothing with spoken replies off, nor for another agent', async () => {
    for (const options of [{ voice: 'off' }, { kind: 'codex' }, { kind: 'opencode' }]) {
      const world = await started(options)
      await world.turn()
      await world.state('waiting')
      await pass(5000)
      expect([options, world.of('reply'), world.of('voice')]).toEqual([options, [], []])
    }
  })

  it('asks an empty answer again three times, then says once that there was no text', async () => {
    const world = await started({ replies: [] })
    await world.turn()
    await pass(EVERY_RETRY_MS)
    expect(takes(world)).toBe(5)
    expect(world.spoken.notice.value).toBe('silent')
    expect(world.of('voice')).toEqual([])
  })

  it('reads the reply that arrives on the second try, without its code', async () => {
    const world = await started()
    await world.turn(null)
    world.engine.kept = 'Fixed.\n```\nrm -rf /\n```'
    await pass(TAKE_AGAIN_MS[0])
    expect(world.of('voice')).toEqual([['voice', 'Fixed. Code on screen.', false]])
    expect(world.spoken.notice.value).toBe('')
  })

  it('does not take a done that was already there when the listening started', async () => {
    const world = setup()
    await world.state('done')
    world.free.start('tab-1')
    await pass(5000)
    expect(world.of('reply')).toEqual([['reply', 'arm', 'tab-1']])
  })

  it('drops a reply on its way only when a sentence sent by voice replaced its turn', async () => {
    const world = await started()
    await world.state('working')
    world.engine.slow = 3000
    await world.finish()
    world.said().sentence('and add a test')
    await pass(10_000)
    expect(world.of('enter')).toHaveLength(1)
    expect(world.of('voice')).toEqual([])
  })

  it('still reads a reply that arrives after the next turn started', async () => {
    const world = await started()
    await world.state('working')
    world.engine.slow = 3000
    await world.finish()
    await world.state('working')
    await pass(10_000)
    expect(spoken(world)).toEqual(['I fixed it.'])
  })

  it('still reads a reply that arrives after a second end of the same turn', async () => {
    const world = await started()
    await world.state('working')
    world.engine.slow = 3000
    await world.finish()
    await world.state('done')
    await pass(20_000)
    expect(spoken(world)).toEqual(['I fixed it.'])
    expect(world.spoken.notice.value).toBe('')
  })

  it('keeps a reply that waits its turn when the next turn starts', async () => {
    const world = await started()
    await world.state('working')
    world.said().hearing(true)
    await world.finish()
    await world.state('working')
    world.said().hearing(false)
    await pass(SETTLE_MS)
    expect(spoken(world)).toEqual(['I fixed it.'])
  })

  it('keeps a reply that waits its turn when Claude then waits, and says both', async () => {
    const world = await started()
    await world.state('working')
    world.said().hearing(true)
    await world.finish()
    await world.state('waiting')
    world.said().hearing(false)
    await pass(SETTLE_MS + 2 * (SPEAK_MS + REOPEN_MS))
    expect(spoken(world)).toEqual(['I fixed it.', PHRASES.waiting])
  })

  it('drops the phrase of a wait that ended before it could be said', async () => {
    const world = await started()
    world.said().hearing(true)
    await world.state('waiting')
    await world.state('working')
    world.said().hearing(false)
    await pass(10_000)
    expect(world.of('voice')).toEqual([])
  })

  it('reads once a reply whose end was missed between two listings', async () => {
    const world = await started()
    await world.state('working')
    world.engine.kept = 'Missed.'
    await world.state('working')
    await pass(SPEAK_MS + REOPEN_MS)
    await world.state('working')
    await pass(10_000)
    expect(spoken(world)).toEqual(['Missed.'])
  })

  it('reads a text said before a late arm', async () => {
    const world = await started()
    world.engine.kept = 'Said early.'
    await world.state('working')
    await pass(10_000)
    expect(spoken(world)).toEqual(['Said early.'])
  })

  it('reads a text that arrives five seconds after the turn ended', async () => {
    const world = await started()
    await world.turn(null)
    await pass(5000)
    world.engine.kept = 'Late.'
    await pass(EVERY_RETRY_MS - 5000)
    expect(spoken(world)).toEqual(['Late.'])
  })

  it.each(['timeout', 'link_lost', 'unreachable', 'engine_unreachable'])('asks again after %s', async (code) => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const world = await started()
    await world.state('working')
    world.engine.failures = [code]
    await world.finish()
    await pass(TAKE_AGAIN_MS[0])
    expect(spoken(world)).toEqual(['I fixed it.'])
    expect(world.reports).toEqual([])
  })

  it('reports a failure that lasts through every try, once', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const world = await started()
    await world.state('working')
    world.engine.failures = ['timeout', 'timeout', 'timeout', 'timeout']
    await world.finish()
    await pass(EVERY_RETRY_MS)
    expect(takes(world)).toBe(5)
    expect(world.reports).toEqual(['errors.timeout'])
    expect(world.spoken.notice.value).toBe('')
  })

  it('does not ask again after a refusal of the engine', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const world = await started()
    await world.state('working')
    world.engine.failures = ['reply_restart']
    await world.finish()
    await pass(EVERY_RETRY_MS)
    expect(takes(world)).toBe(2)
    expect(world.spoken.notice.value).toBe('restart')
  })

  it('says a reply was missed once one had been read, until the next one is', async () => {
    const world = await started()
    await world.turn()
    await pass(SPEAK_MS + REOPEN_MS)
    await world.turn(null)
    await pass(EVERY_RETRY_MS)
    expect(world.spoken.notice.value).toBe('missed')
    await world.turn('Next.')
    expect(world.spoken.notice.value).toBe('')
  })

  it('says nothing of a miss when the reply of that turn was already read', async () => {
    const world = await started()
    await world.turn()
    await pass(SPEAK_MS + REOPEN_MS)
    await world.state('done')
    await pass(EVERY_RETRY_MS)
    expect(world.spoken.notice.value).toBe('')
  })

  it('waits while he speaks, and drops the reply when his sentence is sent', async () => {
    const world = await started()
    await world.state('working')
    world.said().hearing(true)
    await world.finish()
    await pass(3000)
    expect(world.of('voice')).toEqual([])
    world.said().hearing(false)
    world.said().transcribing(true)
    await pass(SETTLE_MS + 500)
    expect(world.of('voice')).toEqual([])
    world.said().transcribing(false)
    await flush()
    world.said().sentence('and add a test')
    await pass(5000)
    expect(world.of('insert')).toEqual([['insert', 'and add a test']])
    expect(world.of('enter')).toHaveLength(1)
    expect(world.of('voice')).toEqual([])
  })

  it('does not start between the end of his speech and its transcription', async () => {
    const world = await started()
    await world.state('working')
    world.said().hearing(true)
    await world.finish()
    world.said().hearing(false)
    await pass(50)
    world.said().transcribing(true)
    await pass(5000)
    expect(world.of('voice')).toEqual([])
    expect(world.mic.open).toBe(true)
    world.said().transcribing(false)
    await pass(SETTLE_MS)
    expect(world.of('voice')).toHaveLength(1)
  })

  it('does not start in that gap either when the reply arrives inside it', async () => {
    const world = await started()
    await world.turn(null)
    world.engine.kept = 'I fixed it.'
    await pass(TAKE_AGAIN_MS[0] - 60)
    world.said().hearing(true)
    await pass(10)
    world.said().hearing(false)
    await pass(60)
    expect(world.of('voice')).toEqual([])
    world.said().transcribing(true)
    await pass(5000)
    expect(world.of('voice')).toEqual([])
  })

  it('keeps waiting while a second sentence is being spoken when the first one arrives', async () => {
    const world = await started()
    await world.state('working')
    world.said().hearing(true)
    await world.finish()
    world.said().transcribing(true)
    world.said().transcribing(false)
    world.said().sentence('no, forget it, annule')
    await pass(5000)
    expect(world.of('enter')).toEqual([])
    expect(world.of('voice')).toEqual([])
    world.said().hearing(false)
    await pass(SETTLE_MS)
    expect(world.of('voice')).toHaveLength(1)
  })

  it('speaks after a moment when what he said came to nothing', async () => {
    const world = await started()
    await world.state('working')
    world.said().hearing(true)
    await world.finish()
    world.said().hearing(false)
    await pass(SETTLE_MS - 1)
    expect(world.of('voice')).toEqual([])
    await pass(1)
    expect(world.of('voice')).toHaveLength(1)
  })

  it('does not wait for ever on a phone that drops what it heard', async () => {
    const world = await started()
    await world.state('working')
    world.said().partial('um')
    await world.finish()
    await pass(PARTIAL_STALE_MS - 1)
    expect(world.of('voice')).toEqual([])
    await pass(1 + SETTLE_MS)
    expect(world.of('voice')).toHaveLength(1)
  })

  it('says once for each wait that Claude waits, also when it already waited at the start', async () => {
    const world = setup()
    await world.state('waiting')
    world.free.start('tab-1')
    await pass(SPEAK_MS + 1000)
    expect(world.of('voice')).toEqual([['voice', PHRASES.waiting, false]])
    world.onScreen.value = ''
    await flush()
    world.onScreen.value = ID
    await pass(1000)
    expect(world.of('voice')).toHaveLength(1)
    await world.state('working')
    await world.state('waiting')
    await flush()
    expect(world.of('voice')).toHaveLength(2)
    expect(world.mic.open).toBe(false)
  })

  it('reads a text said while the tab keeps working, once, at the next listing', async () => {
    const world = await started()
    await world.state('working')
    world.engine.kept = 'Half way.'
    expect(world.of('voice')).toEqual([])
    await world.list()
    expect(spoken(world)).toEqual(['Half way.'])
    await pass(SPEAK_MS + REOPEN_MS)
    await world.list()
    await pass(10_000)
    expect(spoken(world)).toEqual(['Half way.'])
  })

  it('asks at each listing while working, also on a tab that already worked when the listening started', async () => {
    const world = setup()
    await world.state('working')
    world.free.start('tab-1')
    await flush()
    await world.list()
    await world.list()
    expect(takes(world)).toBe(2)
  })

  it.each([
    ['for a tab that is not on screen', (world) => (world.onScreen.value = '')],
    ['for a hidden window', () => (document.visibilityState = 'hidden')],
    ['once spoken replies are off', (world) => (world.chosen.value = 'off')]
  ])('asks nothing at a listing %s', async (_, away) => {
    const world = await started()
    await world.state('working')
    away(world)
    await flush()
    const before = takes(world)
    await world.list()
    await world.list()
    expect(takes(world)).toBe(before)
  })

  it('asks at a listing only once the machine has answered it', async () => {
    const world = await started()
    await world.state('working')
    const before = takes(world)
    for (const status of ['error', 'busy', 'loading']) {
      await world.list(status)
    }
    expect(takes(world)).toBe(before)
    await world.list()
    expect(takes(world)).toBe(before + 1)
  })

  it('never reads a reply that a sentence sent by voice has replaced', async () => {
    const world = await started()
    await world.state('working')
    world.engine.kept = 'Old.'
    world.said().sentence('and add a test')
    await flush()
    await world.state('working')
    await world.list()
    await pass(10_000)
    expect(world.of('enter')).toHaveLength(1)
    expect(world.of('voice')).toEqual([])
  })

  it('does not hold the Enter for a take that hangs, and has nothing forgotten once that take answered late', async () => {
    const world = await started()
    await world.state('working')
    world.engine.slow = 30_000
    await world.list()
    const from = world.events.length
    world.said().sentence('and add a test')
    await flush()
    expect(world.of('enter')).toHaveLength(1)
    await pass(30_000)
    const since = world.events.slice(from).filter(([event, action]) => event === 'enter' || action === 'arm')
    expect(since).toEqual([['enter']])
  })

  it('keeps a reply said during a slow take that a sentence was sent behind', async () => {
    const world = await started()
    await world.state('working')
    world.engine.slow = 30_000
    await world.list()
    world.said().sentence('and add a test')
    await flush()
    world.engine.slow = 0
    world.engine.kept = 'New.'
    await pass(30_000)
    await world.list()
    await pass(10_000)
    expect(spoken(world)).toEqual(['New.'])
  })

  it('still has the engine forget after a slow take that failed', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const world = await started()
    await world.state('working')
    world.engine.slow = 30_000
    world.engine.failures = ['timeout']
    await world.list()
    const from = world.events.length
    world.said().sentence('and add a test')
    await flush()
    await pass(30_000)
    expect(world.events.slice(from).filter(([, action]) => action === 'arm')).toEqual([['reply', 'arm', 'tab-1']])
  })

  it('asks a failed arm again at the next listing, and reads at the one after', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const world = await started()
    await world.state('working')
    world.engine.armFailures = ['timeout']
    world.said().sentence('and add a test')
    await pass(SETTLE_MS)
    await world.list()
    world.engine.kept = 'New.'
    await world.list()
    await pass(10_000)
    expect(spoken(world)).toEqual(['New.'])
  })

  it('still takes while working after a reading of the hooks found none', async () => {
    const world = await started({ listed: { ...READY, hooks: [] } })
    expect(world.spoken.notice.value).toBe('setup')
    await world.state('working')
    world.engine.kept = 'Read anyway.'
    await world.list()
    await pass(10_000)
    expect(spoken(world)).toEqual(['Read anyway.'])
    expect(world.spoken.notice.value).toBe('')
  })

  it('takes again at listings once an arm succeeded after a refusal', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const world = setup()
    world.engine.armFailures = ['reply_restart']
    world.free.start('tab-1')
    await flush()
    await world.state('working')
    const before = takes(world)
    await world.list()
    expect(takes(world)).toBe(before + 1)
  })

  it('does not put a reply that holds only a dash in the place of one that waits', async () => {
    const world = await started()
    await world.state('working')
    world.said().hearing(true)
    world.engine.kept = 'I fixed it.'
    await world.list()
    world.engine.kept = '\u2014'
    await world.list()
    world.said().hearing(false)
    await pass(SETTLE_MS + 2 * (SPEAK_MS + REOPEN_MS))
    expect(spoken(world)).toEqual(['I fixed it.'])
  })

  it('leaves the old reply readable when the Enter is refused', async () => {
    const world = await started()
    await world.state('working')
    world.panes.value['tab-1'].submit = () => false
    world.engine.kept = 'Old.'
    world.said().sentence('and add a test')
    await pass(SETTLE_MS)
    await world.list()
    await pass(10_000)
    expect(spoken(world)).toEqual(['Old.'])
  })

  it('does not read the old reply when the engine could not be made to forget it', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const world = await started()
    await world.state('working')
    world.engine.kept = 'Old.'
    world.engine.armFailures = ['timeout']
    world.said().sentence('and add a test')
    await pass(SETTLE_MS)
    await world.list()
    await world.state('working')
    await pass(10_000)
    expect(world.of('voice')).toEqual([])
    world.engine.kept = 'New.'
    await world.list()
    expect(spoken(world)).toEqual(['New.'])
  })

  it('keeps a reply that arrived while a dialog, the settings or the menu covered the tab', async () => {
    const world = await started()
    await world.state('working')
    world.covered.value = true
    await flush()
    world.engine.kept = 'Kept.'
    world.covered.value = false
    await pass(REOPEN_MS)
    await world.list()
    await pass(10_000)
    expect(spoken(world)).toEqual(['Kept.'])
  })

  it('forgets the reply when he went to another tab under a cover', async () => {
    const world = await started()
    await world.state('working')
    world.covered.value = true
    await flush()
    world.onScreen.value = draftId('m1', 'tab-2')
    await flush()
    world.covered.value = false
    await flush()
    world.engine.kept = 'Old.'
    world.onScreen.value = ID
    await pass(REOPEN_MS)
    await world.list()
    await pass(10_000)
    expect(world.of('voice')).toEqual([])
  })

  it('never reads after his return the reply of a turn that ended while another tab was shown', async () => {
    const world = await started()
    await world.state('working')
    world.onScreen.value = draftId('m1', 'tab-2')
    await flush()
    await world.finish('Old.')
    world.onScreen.value = ID
    await flush()
    await world.state('working')
    await world.list()
    await pass(10_000)
    expect(world.of('voice')).toEqual([])
  })

  it('says nothing of a miss when the end of a turn he was away for is listed after his return', async () => {
    const world = await started()
    await world.turn()
    await pass(SPEAK_MS + REOPEN_MS)
    await world.state('working')
    world.onScreen.value = ''
    await flush()
    world.onScreen.value = ID
    await flush()
    await world.finish(null)
    await pass(EVERY_RETRY_MS)
    expect(world.spoken.notice.value).toBe('')
  })

  it('reads only the newest of two replies that wait while another is spoken', async () => {
    const world = await started()
    await world.state('working')
    for (const words of ['First.', 'Second.', 'Third.']) {
      world.engine.kept = words
      await world.list()
    }
    await pass(3 * (SPEAK_MS + REOPEN_MS))
    expect(spoken(world)).toEqual(['First.', 'Third.'])
  })

  it('asks nothing at a listing of a tab that waits or is done', async () => {
    const world = await started()
    await world.turn()
    await pass(EVERY_RETRY_MS)
    const done = takes(world)
    await world.list()
    await world.state('waiting')
    await world.list()
    expect(takes(world)).toBe(done)
  })

  it('asks nothing more at a listing of a machine that gives no reply', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const world = await started({ refused: { arm: 'reply_tmux' } })
    await world.state('working')
    const before = takes(world)
    await world.list()
    expect(takes(world)).toBe(before)
  })

  it('says and changes nothing when a listing finds no text, or fails', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const world = await started()
    await world.turn()
    await pass(SPEAK_MS + REOPEN_MS)
    await world.state('working')
    await world.list()
    world.engine.failures = ['timeout']
    await world.list()
    await pass(10_000)
    expect(world.spoken.notice.value).toBe('')
    expect(world.reports).toEqual([])
    expect(spoken(world)).toEqual(['I fixed it.'])
  })

  it('never has two takes on their way', async () => {
    const world = await started()
    await world.state('working')
    const before = takes(world)
    world.engine.slow = 12_000
    await world.list()
    await world.list()
    await world.list()
    expect(takes(world)).toBe(before + 1)
    await pass(12_000)
    await world.list()
    expect(takes(world)).toBe(before + 2)
  })

  it('says nothing of a miss at the end of a turn whose reply was read while it worked', async () => {
    const world = await started()
    await world.turn()
    await pass(SPEAK_MS + REOPEN_MS)
    await world.state('working')
    world.engine.kept = 'Half way.'
    await world.list()
    await pass(SPEAK_MS + REOPEN_MS)
    await world.finish(null)
    await pass(EVERY_RETRY_MS)
    expect(world.spoken.notice.value).toBe('')
  })

  it.each([
    [{ refused: { arm: 'reply_engine' } }, 'setup'],
    [{ refused: { arm: 'reply_tmux' } }, 'tmux'],
    [{ refused: { arm: 'reply_restart' } }, 'restart'],
    [{ listed: { ...READY, replies: false } }, 'setup'],
    [{ listed: { ...READY, engine: 'absent' } }, 'setup'],
    [{ listed: { ...READY, hooks: [{ agent: 'claude', standing: 'absent' }] } }, 'setup'],
    [{}, '']
  ])('says what is missing on the machine %#', async (options, notice) => {
    const world = await started(options)
    expect(world.spoken.notice.value).toBe(notice)
    expect(world.reports).toEqual([])
  })

  it('does not blame a server for the voice of the device', async () => {
    const error = vi.spyOn(console, 'error').mockImplementation(() => {})
    const world = await started({ refused: { play: 'dictation_failed' } })
    await world.turn()
    await pass(REOPEN_MS)
    expect(world.reports).toEqual(['replies.deviceFailed'])
    expect(world.mic.open).toBe(true)
    error.mockRestore()
  })

  it('reports a server that gives no sound, and keeps listening', async () => {
    const error = vi.spyOn(console, 'error').mockImplementation(() => {})
    const world = await started({ voice: 'server', refused: { fetch: 'voice_failed' } })
    await world.turn()
    await pass(FETCH_MS)
    await nextTick()
    expect(world.reports).toEqual(['replies.noSound'])
    expect(world.mic.open).toBe(true)
    expect(world.spoken.speaking.value).toBe(false)
    error.mockRestore()
  })
})

const ON = { on: true, checks: {} }
const watches = (world) => world.opened.filter((line) => line.watch)
const interrupt = async (world) => {
  watches(world).at(-1).said.interrupted()
  await flush()
}

async function reading(options = {}) {
  const world = await started({ interrupting: ON, ...options })
  await world.turn()
  await flush()
  return world
}

describe('stopping the reading by voice', () => {
  it('opens no watch and asks for no output while off', async () => {
    const world = await started()
    await world.turn()
    await pass(SPEAK_MS + REOPEN_MS)
    expect(watches(world)).toEqual([])
    expect(world.outputs).toEqual([])
    expect(world.of('voice')).toEqual([['voice', 'I fixed it.', false]])
  })

  it('watches before the voice starts, and closes the watch when the reading ends', async () => {
    const world = await reading()
    expect(world.events.filter(([name]) => name === 'watch' || name === 'voice')).toEqual([
      ['watch', 'open', false],
      ['voice', 'I fixed it.', true]
    ])
    watches(world)[0].said.watched(0)
    watches(world)[0].said.watched(300)
    await pass(SPEAK_MS)
    expect(world.mic.open).toBe(false)
    expect(world.readings).toEqual([{ why: 'short', ms: 300 }])
    await pass(REOPEN_MS)
    expect(world.mic.open).toBe(true)
    expect(world.opened.at(-1).watch).toBeUndefined()
  })

  it('closes the watch when the reading fails', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const world = await reading({ refused: { play: 'voice_failed' } })
    expect(watches(world)).toHaveLength(1)
    expect(world.mic.open).toBe(false)
    expect(world.readings).toEqual([{ why: 'short', ms: 0 }])
    await pass(REOPEN_MS)
    expect(world.mic.open).toBe(true)
    expect(world.opened.at(-1).watch).toBeUndefined()
  })

  it('closes the watch when the voice is stopped by a tap, and when free listening ends', async () => {
    for (const leave of [(world) => world.spoken.hush(), (world) => world.free.end(), (world) => world.scope.stop()]) {
      const world = await reading()
      expect(world.mic.open).toBe(true)
      leave(world)
      await flush()
      expect(world.mic.open).toBe(false)
    }
  })

  it('stops the reading once and drops the queue, and goes on listening with « Online »', async () => {
    const world = await reading({ replies: ['First reply.', 'Second reply.'] })
    await world.turn()
    await interrupt(world)
    await interrupt(world)
    expect(world.of('hushed')).toHaveLength(1)
    expect(world.spoken.speaking.value).toBe(false)
    await pass(10_000)
    expect(spoken(world)).toEqual(['First reply.'])
    expect(world.mic.open).toBe(true)
    expect(world.free.phase.value).toBe('listening')
    expect(watches(world)).toHaveLength(1)
    expect(world.opened).toHaveLength(2)
    expect(world.readings).toEqual([{ why: 'interrupted' }])
  })

  it('sends a short answer said after the interruption', async () => {
    const world = await reading()
    await interrupt(world)
    watches(world)[0].said.sentence('oui')
    await pass(5000)
    expect(world.of('insert')).toEqual([['insert', 'oui']])
    expect(world.of('enter')).toHaveLength(1)
  })

  it('never submits what sounds like the reply, says so, and watches no more until free listening restarts', async () => {
    const reply = 'I fixed the export and all the tests pass now.'
    const world = await reading({ replies: [reply, 'Next reply.', 'Last reply.'] })
    await interrupt(world)
    watches(world)[0].said.sentence('fixed the export and all the tests')
    await pass(10_000)
    expect(world.of('enter')).toEqual([])
    expect(world.reports).toContain('listening.unsentEcho')
    expect(world.readings.at(-1)).toEqual({ why: 'echo' })
    await world.turn()
    await pass(SPEAK_MS + REOPEN_MS)
    expect(spoken(world)).toContain('Next reply.')
    expect(watches(world)).toHaveLength(1)
    expect(world.readings.at(-1)).toEqual({ why: 'echo' })
    world.free.end()
    await flush()
    world.free.start('tab-1')
    await flush()
    await world.turn()
    await flush()
    expect(watches(world)).toHaveLength(2)
  })

  it('takes two words of the reply for an echo, and says so to who keeps the transcripts', async () => {
    const world = await reading({ replies: ['I fixed the export and all the tests pass now.'] })
    await interrupt(world)
    expect(watches(world)[0].said.sentence('tests pass')).toBe('echo')
    await pass(10_000)
    expect(world.of('enter')).toEqual([])
    expect(world.reports).toContain('listening.unsentEcho')
    expect(world.readings.at(-1)).toEqual({ why: 'echo' })
  })

  it('marks no other sentence as an echo', async () => {
    const world = await reading()
    await interrupt(world)
    expect(watches(world)[0].said.sentence('oui')).not.toBe('echo')
  })

  it('looks for an echo in the first sentence only', async () => {
    const reply = 'I fixed the export and all the tests pass now.'
    const world = await reading({ replies: [reply] })
    await interrupt(world)
    watches(world)[0].said.sentence('oui')
    await pass(5000)
    watches(world)[0].said.sentence('fixed the export and all the tests')
    await pass(5000)
    expect(world.of('enter')).toHaveLength(2)
  })

  it('waits for the phone service to end the watch, then listens again', async () => {
    const world = await reading({ goesOn: false })
    await interrupt(world)
    await pass(REOPEN_MS + 1000)
    expect(world.opened).toHaveLength(2)
    watches(world)[0].resolve('stopped')
    await flush()
    expect(world.opened).toHaveLength(3)
    expect(world.opened.at(-1).watch).toBeUndefined()
    expect(world.mic.open).toBe(true)
    expect(world.free.awake.value).toBe('tab-1')
    world.said().sentence('oui')
    await pass(5000)
    expect(world.of('enter')).toHaveLength(1)
  })

  it('guards against the echo with the phone service too', async () => {
    const world = await reading({ goesOn: false, replies: ['I fixed the export and all the tests pass now.'] })
    await interrupt(world)
    watches(world)[0].resolve('stopped')
    await flush()
    world.said().sentence('fixed the export and all the tests')
    await pass(5000)
    expect(world.of('enter')).toEqual([])
    expect(world.reports).toContain('listening.unsentEcho')
  })

  it('closes the microphone when the tab changes during the 300 ms after an interruption', async () => {
    const world = await reading()
    await interrupt(world)
    await pass(REOPEN_MS - 200)
    expect(world.mic.open).toBe(true)
    world.onScreen.value = draftId('m1', 'tab-2')
    await flush()
    expect(world.mic.open).toBe(false)
    await pass(5000)
    expect(world.mic.open).toBe(false)
  })

  it('closes the microphone again for a second reading', async () => {
    const world = await reading()
    await interrupt(world)
    await pass(REOPEN_MS)
    const release = world.aloud.hold()
    await flush()
    expect(world.mic.open).toBe(false)
    release()
    await pass(REOPEN_MS)
    expect(world.mic.open).toBe(true)
  })

  it('releases the microphone at once when the tab is hidden, covered or waiting during the reading', async () => {
    for (const leave of [(world) => (world.onScreen.value = ''), (world) => (world.covered.value = true), (world) => world.state('waiting')]) {
      const world = await reading()
      expect(world.mic.open).toBe(true)
      await leave(world)
      await flush()
      expect(world.mic.open).toBe(false)
    }
  })

  it('still reads aloud when the watch is refused, and says so', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const world = await reading({ watching: 'refused' })
    await pass(SPEAK_MS + REOPEN_MS)
    expect(spoken(world)).toEqual(['I fixed it.'])
    expect(world.readings).toEqual([{ why: 'closed' }])
    expect(world.free.awake.value).toBe('tab-1')
    expect(world.mic.open).toBe(true)
  })

  it('still reads aloud after one second when the watch is slow to open', async () => {
    const world = await reading({ watching: 'slow' })
    await pass(999)
    expect(spoken(world)).toEqual([])
    await pass(1)
    expect(spoken(world)).toEqual(['I fixed it.'])
    await pass(SPEAK_MS + REOPEN_MS)
    expect(world.readings).toEqual([{ why: 'closed' }])
    expect(world.mic.open).toBe(true)
    expect(world.opened.at(-1).watch).toBeUndefined()
  })

  it('records a watch that ended by itself, and goes on listening after the reading', async () => {
    const world = await reading()
    watches(world)[0].resolve('stopped')
    await flush()
    expect(world.free.awake.value).toBe('tab-1')
    expect(world.readings).toEqual([{ why: 'closed' }])
    await pass(SPEAK_MS + REOPEN_MS)
    expect(world.mic.open).toBe(true)
  })

  it('asks for the speakers of the device only for a watched reading on them', async () => {
    const checked = { on: true, checks: { 'device|speakers|Example speakers': 'passed' } }
    expect((await reading({ output: SPEAKERS, interrupting: checked })).routes).toEqual([true])
    expect((await reading({ output: SPEAKERS, interrupting: checked, watching: 'refused' })).routes).toEqual([false])
    expect((await reading({ output: SPEAKERS })).routes).toEqual([false])
    expect((await reading()).routes).toEqual([false])
    expect((await reading({ interrupting: { on: false, checks: {} }, output: SPEAKERS })).routes).toEqual([false])
  })

  it('opens no watch on speakers without a passed check, and one with it', async () => {
    const unchecked = await reading({ output: SPEAKERS })
    expect(watches(unchecked)).toEqual([])
    expect(unchecked.readings).toEqual([{ why: 'unchecked' }])
    const passed = await reading({ output: SPEAKERS, interrupting: { on: true, checks: { 'device|speakers|Example speakers': 'passed' } } })
    expect(watches(passed)).toHaveLength(1)
  })

  it('opens no watch on an output that is not known', async () => {
    const world = await reading({ output: { kind: 'unknown', cancels: false, name: '' } })
    expect(watches(world)).toEqual([])
    expect(world.readings).toEqual([])
  })

  it('never watches the sentence said while Claude waits for an answer', async () => {
    const world = await started({ interrupting: ON })
    await world.state('waiting')
    await flush()
    expect(spoken(world)).toEqual([PHRASES.waiting])
    expect(watches(world)).toEqual([])
  })
})

const LONG_REPLY = [
  'I fixed the export and it writes every column now.',
  'The tests of the importer all pass on this branch.',
  'Nothing else of the project was touched by this work.',
  'You can merge the pull request when you like.'
].join(' ')

function inPieces({ failing = 0 } = {}) {
  return (events, mic) => {
    let fetched = 0
    const context = {
      destination: {},
      resume: async () => {},
      suspend: async () => {},
      decodeAudioData: async ({ text }) => ({ duration: SPEAK_MS / 1000, text }),
      createBufferSource() {
        let timer = null
        const source = {
          onended: null,
          connect: () => {},
          start: () => {
            events.push(['voice', source.buffer.text, mic.open])
            timer = setTimeout(() => source.onended?.(), SPEAK_MS)
          },
          stop: () => clearTimeout(timer)
        }
        return source
      }
    }
    const api = {
      async speechFetch(text) {
        events.push(['fetch', text])
        fetched += 1
        const mine = fetched
        await new Promise((resolve) => setTimeout(resolve, FETCH_MS))
        if (mine === failing) {
          throw { code: 'voice_failed' }
        }
        return { text }
      },
      speechCancel: async () => events.push(['cancel']),
      speechPlayable: () => false
    }
    return createVoiceOut(api, createPlayer(() => context))
  }
}

describe('a reply prepared and read in pieces', () => {
  const pieces = piecesOf(LONG_REPLY)
  const fetches = (world) => world.of('fetch').map(([, text]) => text)

  async function read(options = {}) {
    const world = await started({ voice: 'server', replies: [LONG_REPLY], speaks: inPieces(), ...options })
    await world.turn()
    await pass(FETCH_MS)
    return world
  }

  it('is prepared during a noise, and played half a second after it', async () => {
    const world = await started({ voice: 'server', replies: [LONG_REPLY], speaks: inPieces() })
    await world.state('working')
    world.said().hearing(true)
    await world.finish()
    await pass(10_000)
    expect(fetches(world)).toEqual([pieces[0]])
    expect(world.of('voice')).toEqual([])
    world.said().hearing(false)
    await pass(SETTLE_MS - 1)
    expect(world.of('voice')).toEqual([])
    await pass(1)
    expect(spoken(world)).toEqual([pieces[0]])
  })

  it('is not prepared while his words are being written out', async () => {
    const world = await started({ voice: 'server', replies: [LONG_REPLY], speaks: inPieces() })
    await world.state('working')
    world.said().transcribing(true)
    await world.finish()
    await pass(5000)
    expect(fetches(world)).toEqual([])
  })

  it('keeps the microphone watched from the first piece to the last, with one watch', async () => {
    const world = await read({ interrupting: ON })
    expect(pieces.length).toBeGreaterThan(2)
    for (let piece = 1; piece < pieces.length; piece += 1) {
      expect(world.mic.open).toBe(true)
      expect(world.spoken.speaking.value).toBe(true)
      await pass(SPEAK_MS)
    }
    expect(world.of('voice').every(([, , open]) => open)).toBe(true)
    await pass(SPEAK_MS)
    expect(spoken(world)).toEqual(pieces)
    expect(watches(world)).toHaveLength(1)
    expect(world.spoken.speaking.value).toBe(false)
    expect(world.mic.open).toBe(false)
    await pass(REOPEN_MS)
    expect(world.mic.open).toBe(true)
    expect(world.opened.at(-1).watch).toBeUndefined()
  })

  it('keeps the microphone closed from the first piece to the last without a watch', async () => {
    const world = await read()
    await pass(pieces.length * SPEAK_MS - 1)
    expect(world.mic.open).toBe(false)
    expect(world.of('voice').every(([, , open]) => !open)).toBe(true)
    await pass(1 + REOPEN_MS)
    expect(world.mic.open).toBe(true)
  })

  it('stops fetching the later pieces when he speaks over it', async () => {
    const world = await read({ interrupting: ON })
    await interrupt(world)
    await pass(20_000)
    expect(fetches(world)).toEqual(pieces.slice(0, 2))
    expect(spoken(world)).toEqual([pieces[0]])
    expect(world.of('cancel')).toHaveLength(1)
  })

  it('takes words of a piece not yet played for an echo', async () => {
    const world = await read({ interrupting: ON })
    await interrupt(world)
    expect(watches(world)[0].said.sentence('merge the pull request when you like')).toBe('echo')
  })

  it('reports a later piece that fails once, then closes the watch and listens again', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const world = await read({ interrupting: ON, speaks: inPieces({ failing: 2 }) })
    await pass(SPEAK_MS)
    expect(world.reports).toEqual(['replies.noSound'])
    expect(world.spoken.speaking.value).toBe(false)
    expect(world.mic.open).toBe(false)
    await pass(REOPEN_MS)
    expect(world.mic.open).toBe(true)
    expect(world.opened.at(-1).watch).toBeUndefined()
    vi.restoreAllMocks()
  })
})
