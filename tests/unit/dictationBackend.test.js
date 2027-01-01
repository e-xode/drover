import { describe, expect, it } from 'vitest'
import { createDictation } from '../../src/backend/dictation'

function core(answers) {
  const calls = []
  const invoke = async (command, args) => {
    calls.push(args ? [command, args] : [command])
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
  return { calls, channels, commands: () => calls.map(([command]) => command), ...createDictation(invoke, openChannel) }
}

const refusal = (code) => Object.assign(new Error(code), { code })

describe('dictation through the core', () => {
  it('says it records before it waits for the text', async () => {
    const backend = core({ dictation_start: ['recording'], dictation_heard: ['hello'] })
    let asked = null
    expect(await backend.dictate('fr', { recording: () => (asked = backend.commands()) })).toBe('hello')
    expect(asked).toEqual(['dictation_start'])
    expect(backend.calls).toEqual([['dictation_start', { language: 'fr', live: backend.channels[0] }], ['dictation_heard']])
  })

  it('passes on what is heard while it records, and nothing after', async () => {
    let release = null
    const backend = core({ dictation_start: ['recording'], dictation_heard: [new Promise((resolve) => (release = resolve))] })
    const said = []
    const done = backend.dictate('en', { partial: (text) => said.push(text) })
    const [live] = backend.channels
    await Promise.resolve()
    live.onmessage({ text: 'run the' })
    live.onmessage({ text: 'run the tests' })
    release('run the tests')
    expect(await done).toBe('run the tests')
    live.onmessage({ text: 'late' })
    expect(said).toEqual(['run the', 'run the tests'])
  })

  it('says when the recording has stopped by itself and the words are being written', async () => {
    let release = null
    const backend = core({ dictation_start: ['recording'], dictation_heard: [new Promise((resolve) => (release = resolve))] })
    const said = []
    let ending = 0
    const done = backend.dictate('en', { partial: (text) => said.push(text), ending: () => (ending += 1) })
    await Promise.resolve()
    backend.channels[0].onmessage({ ending: true })
    release('hello')
    expect(await done).toBe('hello')
    expect([ending, said]).toEqual([1, []])
  })

  it('opens the speech window when the phone cannot record inside Drover', async () => {
    const backend = core({ dictation_start: ['sheet'], dictate: ['hello'] })
    expect(await backend.dictate('fr')).toBe('hello')
    expect(backend.calls).toEqual([['dictation_start', { language: 'fr', live: backend.channels[0] }], ['dictate', { language: 'fr' }]])
  })

  it('forgets the speech window once another transcriber is chosen', async () => {
    const backend = core({ dictation_start: [refusal('dictation_failed'), 'cancelled'] })
    await expect(backend.dictate('en')).rejects.toMatchObject({ code: 'dictation_failed' })
    backend.forgetSheet()
    expect(await backend.dictate('en')).toBeNull()
    expect(backend.commands()).toEqual(['dictation_start', 'dictation_start'])
  })

  it('gives nothing, and says so, when the recording was dropped before it began', async () => {
    const backend = core({ dictation_start: ['cancelled'] })
    let dropped = 0
    expect(await backend.dictate('en', { dropped: () => (dropped += 1) })).toBeNull()
    expect(dropped).toBe(1)
    expect(backend.commands()).toEqual(['dictation_start'])
  })

  it('opens no window on the tap that was refused the microphone', async () => {
    const backend = core({ dictation_start: [refusal('dictation_denied')] })
    await expect(backend.dictate('en')).rejects.toMatchObject({ code: 'dictation_denied' })
    expect(backend.commands()).toEqual(['dictation_start'])
  })

  it('opens the speech window once after a recording that failed', async () => {
    const backend = core({
      dictation_start: ['recording', 'recording'],
      dictation_heard: [refusal('dictation_failed'), 'again'],
      dictate: ['from the window']
    })
    await expect(backend.dictate('en')).rejects.toMatchObject({ code: 'dictation_failed' })
    expect(await backend.dictate('en')).toBe('from the window')
    expect(await backend.dictate('en')).toBe('again')
    expect(backend.commands()).toEqual(['dictation_start', 'dictation_heard', 'dictate', 'dictation_start', 'dictation_heard'])
  })

  it('records again after a recording that heard nothing', async () => {
    const backend = core({ dictation_start: ['recording', 'recording'], dictation_heard: [refusal('dictation_nothing'), 'again'] })
    await expect(backend.dictate('en')).rejects.toMatchObject({ code: 'dictation_nothing' })
    expect(await backend.dictate('en')).toBe('again')
  })

  it('stops and cancels with a command of their own', async () => {
    const backend = core({})
    await backend.dictationStop()
    await backend.dictationCancel()
    expect(backend.commands()).toEqual(['dictation_stop', 'dictation_cancel'])
  })
})

describe('dictation asked by hands-free', () => {
  it('says so to the core', async () => {
    const backend = core({ dictation_start: ['recording'], dictation_heard: ['hello'] })
    await backend.dictate('fr', {}, { handsFree: true })
    expect(backend.calls[0]).toEqual(['dictation_start', { language: 'fr', live: backend.channels[0], handsFree: true }])
  })

  it('never opens the speech window of the phone', async () => {
    const backend = core({ dictation_start: ['sheet'] })
    await expect(backend.dictate('fr', {}, { handsFree: true })).rejects.toMatchObject({ code: 'dictation_failed' })
    expect(backend.commands()).toEqual(['dictation_start'])
  })

  it('does not send the next tap to the speech window after a failure', async () => {
    const backend = core({ dictation_start: ['recording', 'recording'], dictation_heard: [refusal('dictation_failed'), 'hello'] })
    await expect(backend.dictate('fr', {}, { handsFree: true })).rejects.toMatchObject({ code: 'dictation_failed' })
    expect(await backend.dictate('fr')).toBe('hello')
  })
})

describe('dictation told how long to stay deaf', () => {
  it('says it to the core beside the language', async () => {
    const backend = core({ dictation_start: ['recording'], dictation_heard: ['hello'] })
    await backend.dictate('fr', {}, { deaf: 250 })
    expect(backend.calls[0]).toEqual(['dictation_start', { language: 'fr', live: backend.channels[0], deaf: 250 }])
  })
})
