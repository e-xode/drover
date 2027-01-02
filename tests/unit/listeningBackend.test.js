import { afterEach, describe, expect, it, vi } from 'vitest'
import { createListening } from '../../src/backend/listening'
import { createMockBackend } from '../../src/backend/mock'

function core(answers = {}) {
  const calls = []
  const invoke = async (command, args) => {
    calls.push([command, args])
    const answer = answers[command]?.shift()
    if (answer instanceof Error) {
      throw answer
    }
    return answer
  }
  const channels = []
  const openChannel = (onmessage) => {
    const channel = { onmessage }
    channels.push(channel)
    return channel
  }
  return { calls, channels, commands: () => calls.map(([command]) => command), ...createListening(invoke, openChannel) }
}

function heard() {
  const told = []
  const events = Object.fromEntries(['ready', 'transcribing', 'hearing', 'partial', 'sentence', 'failed'].map((name) => [name, (...args) => told.push([name, ...args])]))
  return { told, events }
}

const refusal = (code) => Object.assign(new Error(code), { code })
const settled = () => new Promise((resolve) => setTimeout(resolve))

describe('free listening through the core', () => {
  it('asks with the language and a channel, and is ready once the core has answered', async () => {
    const backend = core()
    const { told, events } = heard()
    const done = backend.listenFreely('fr', events)
    expect(told).toEqual([])
    await settled()
    expect(backend.calls).toEqual([['listening_start', { language: 'fr', live: backend.channels[0] }]])
    expect(told).toEqual([['ready']])
    await backend.listenFreelyStop(true)
    expect(await done).toBe('stopped')
    expect(backend.calls.at(-1)).toEqual(['listening_stop', { over: true }])
  })

  it('passes on what the core tells, and nothing after the end', async () => {
    const backend = core()
    const { told, events } = heard()
    const done = backend.listenFreely('en', events)
    await settled()
    const [live] = backend.channels
    const { onmessage } = live
    for (const message of [{ text: 'run' }, { hearing: true }, { hearing: false }, { transcribing: true }, { transcribing: false }, { sentence: 'run the tests' }, { failed: 'voice_failed' }, { ended: 'left' }]) {
      onmessage(message)
    }
    onmessage({ sentence: 'too late' })
    expect(await done).toBe('left')
    expect(told).toEqual([
      ['ready'],
      ['partial', 'run'],
      ['hearing', true],
      ['hearing', false],
      ['transcribing', true],
      ['transcribing', false],
      ['sentence', 'run the tests'],
      ['failed', 'voice_failed']
    ])
  })

  it('rejects with the code the listening ended on', async () => {
    const backend = core()
    const done = backend.listenFreely('en')
    await settled()
    backend.channels[0].onmessage({ ended: 'voice_key_refused' })
    await expect(done).rejects.toMatchObject({ code: 'voice_key_refused' })
  })

  it('rejects when the core refuses to start', async () => {
    const backend = core({ listening_start: [refusal('dictation_denied')] })
    const { told, events } = heard()
    await expect(backend.listenFreely('en', events)).rejects.toMatchObject({ code: 'dictation_denied' })
    expect(told).toEqual([])
    expect(backend.calls.at(-1)).toEqual(['listening_stop', { over: true }])
  })

  it('hushes the microphone for a whole number of milliseconds', async () => {
    const backend = core()
    await backend.listenFreelyHush(749.2)
    expect(backend.calls).toEqual([['listening_hush', { milliseconds: 750 }]])
  })

  it.each(['stopped', 'left', 'microphone_unavailable', 'voice_key_refused', 'dictation_failed'])('releases the screen when the core ends it on %s', async (ended) => {
    const backend = core()
    const done = backend.listenFreely('en').catch((err) => err.code)
    await settled()
    backend.channels[0].onmessage({ ended })
    expect(await done).toBe(ended)
    expect(backend.calls.slice(1)).toEqual([['listening_stop', { over: true }]])
  })

  it('asks for one stop only when the interface ends it', async () => {
    const backend = core()
    const done = backend.listenFreely('en')
    await settled()
    backend.listenFreelyStop(false)
    await done
    await settled()
    expect(backend.calls.slice(1)).toEqual([['listening_stop', { over: false }]])
  })

  it('never sends a start that was stopped before its turn', async () => {
    const backend = core()
    const { told, events } = heard()
    const done = backend.listenFreely('en', events)
    backend.listenFreelyStop(false)
    expect(await done).toBe('stopped')
    expect(backend.commands()).toEqual(['listening_stop'])
    expect(told).toEqual([])
  })

  function slow() {
    let answer = null
    const backend = core({ listening_start: [new Promise((resolve) => (answer = resolve))] })
    return { backend, answer: () => answer() }
  }

  it('stops again a start that was stopped before the core answered it', async () => {
    const { backend, answer } = slow()
    const done = backend.listenFreely('en')
    await settled()
    backend.listenFreelyStop(true)
    answer()
    expect(await done).toBe('stopped')
    expect(backend.commands()).toEqual(['listening_start', 'listening_stop', 'listening_stop'])
  })

  it('answers a stop only once a start still on its way has been stopped too', async () => {
    const { backend, answer } = slow()
    backend.listenFreely('en')
    await settled()
    let closed = false
    backend.listenFreelyStop(false).then(() => (closed = true))
    await settled()
    expect(closed).toBe(false)
    answer()
    await settled()
    expect(closed).toBe(true)
    expect(backend.commands()).toEqual(['listening_start', 'listening_stop', 'listening_stop'])
  })

  it('sends the next start only once the former one is answered', async () => {
    const { backend, answer } = slow()
    const first = backend.listenFreely('en')
    await settled()
    backend.listenFreely('fr')
    await settled()
    expect(backend.commands()).toEqual(['listening_start'])
    answer()
    expect(await first).toBe('stopped')
    await settled()
    expect(backend.commands()).toEqual(['listening_start', 'listening_start'])
    expect(backend.calls[1][1].language).toBe('fr')
  })

  it('leaves nothing open when a newer start is stopped while an older one is still unanswered', async () => {
    const { backend, answer } = slow()
    const first = backend.listenFreely('en')
    await settled()
    const second = backend.listenFreely('fr')
    backend.listenFreelyStop(true)
    answer()
    expect([await first, await second]).toEqual(['stopped', 'stopped'])
    await settled()
    expect(backend.commands()).toEqual(['listening_start', 'listening_stop', 'listening_stop'])
  })
})

describe('free listening in the preview', () => {
  afterEach(() => vi.useRealTimers())

  function preview(search) {
    vi.useFakeTimers()
    const api = createMockBackend(search)
    const { told, events } = heard()
    const result = api.listenFreely('en', events).catch((err) => err.code)
    return { api, told, result }
  }

  const named = (told) => told.map(([name]) => name).filter((name) => name !== 'partial')

  it('transcribes after the quiet and sends one sentence, then listens on', async () => {
    const { api, told, result } = preview('?voice=server')
    await vi.advanceTimersByTimeAsync(60_000)
    expect(named(told)).toEqual(['ready', 'transcribing', 'transcribing', 'sentence'])
    await api.listenFreelyStop(true)
    expect(await result).toBe('stopped')
  })

  it.each([
    [undefined, 1500],
    [3000, 3000]
  ])('waits for the chosen silence, %s, before it transcribes', async (silence, waited) => {
    vi.useFakeTimers()
    const api = createMockBackend('?voice=server')
    const { told, events } = heard()
    api.listenFreely('en', events, { silence }).catch(() => {})
    await vi.advanceTimersByTimeAsync(0)
    await vi.advanceTimersToNextTimerAsync()
    const started = Date.now()
    while (!named(told).includes('transcribing')) {
      await vi.advanceTimersToNextTimerAsync()
    }
    const partials = 2 * 400
    expect(Date.now() - started).toBe(partials + waited)
    await api.listenFreelyStop(true)
  })

  it('says another sentence when asked to', async () => {
    const { api, told } = preview('?voice=server&free=again')
    await vi.advanceTimersByTimeAsync(20_000)
    expect(told.filter(([name]) => name === 'sentence').length).toBeGreaterThan(1)
    await api.listenFreelyStop(true)
  })

  it('ends its sentence with the word that abandons it', async () => {
    const { api, told } = preview('?voice=server&say=annule')
    await vi.advanceTimersByTimeAsync(20_000)
    expect(told.at(-1)[1]).toMatch(/ annule$/)
    await api.listenFreelyStop(true)
  })

  it.each([
    ['?voice=server&free=denied', 'dictation_denied', []],
    ['?voice=server&free=microphone', 'microphone_unavailable', ['ready']],
    ['?voice=refused', 'voice_key_refused', []],
    ['?voice=off', 'dictation_unavailable', []]
  ])('refuses for %s', async (search, code, before) => {
    const { told, result } = preview(search)
    await vi.advanceTimersByTimeAsync(0)
    expect(await result).toBe(code)
    expect(named(told)).toEqual(before)
  })

  it('says one failure, then ends on the second, as the phone does', async () => {
    const { told, result } = preview('?voice=server&free=failed')
    await vi.advanceTimersByTimeAsync(20_000)
    expect(await result).toBe('dictation_failed')
    expect(named(told)).toEqual(['ready', 'failed'])
  })

  it('sends no sentence when none is said', async () => {
    const { api, told } = preview('?voice=server&free=never')
    await vi.advanceTimersByTimeAsync(20_000)
    expect(named(told)).toEqual(['ready'])
    await api.listenFreelyStop(true)
  })
})

describe('a watch through the core', () => {
  it('asks for it only when set, and passes on what is watched and the interruption', async () => {
    const backend = core()
    const told = []
    const done = backend.listenFreely('en', { watched: (ms) => told.push(['watched', ms]), interrupted: () => told.push(['interrupted']) }, { watch: 'reading' })
    await settled()
    expect(backend.calls).toEqual([['listening_start', { language: 'en', live: backend.channels[0], watch: 'reading' }]])
    const { onmessage } = backend.channels[0]
    for (const message of [{ watched: 0 }, { watched: 200 }, { interrupted: true }, { ended: 'stopped' }]) {
      onmessage(message)
    }
    expect(await done).toBe('stopped')
    expect(told).toEqual([['watched', 0], ['watched', 200], ['interrupted']])
  })

  it('asks with the silence that sends a sentence', async () => {
    const backend = core()
    const done = backend.listenFreely('en', {}, { silence: 2000 })
    await settled()
    expect(backend.calls).toEqual([['listening_start', { language: 'en', live: backend.channels[0], silence: 2000 }]])
    backend.channels[0].onmessage({ ended: 'stopped' })
    expect(await done).toBe('stopped')
  })
})
