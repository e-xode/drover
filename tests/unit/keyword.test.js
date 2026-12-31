import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { createKeyword } from '../../src/backend/keyword'
import { DEFAULT_KEYWORD, KEYWORDS, readKeyword, writeKeyword } from '../../src/shared/keyword'

function memory(entries = {}) {
  const kept = new Map(Object.entries(entries))
  return { getItem: (key) => kept.get(key) ?? null, setItem: (key, value) => kept.set(key, value) }
}

function core(refusal) {
  const calls = []
  const channels = []
  const invoke = async (command, args) => {
    calls.push([command, args])
    if (refusal && command === 'keyword_start') {
      throw refusal
    }
  }
  const openChannel = (onmessage) => {
    const channel = { onmessage }
    channels.push(channel)
    return channel
  }
  return { calls, channels, ...createKeyword(invoke, openChannel) }
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 0))

describe('the keyword kept on the device', () => {
  it('is one of three, « ok majordome » until another is chosen', () => {
    expect(KEYWORDS).toEqual(['majordome', 'ok majordome', 'ok capitaine'])
    expect(DEFAULT_KEYWORD).toBe('ok majordome')
    const storage = memory()
    expect(readKeyword(storage)).toBe(DEFAULT_KEYWORD)
    writeKeyword('ok capitaine', storage)
    expect(readKeyword(storage)).toBe('ok capitaine')
    expect(readKeyword(memory({ 'drover.keyword': 'majordome' }))).toBe('majordome')
    expect(readKeyword(memory({ 'drover.keyword': 'open sesame' }))).toBe(DEFAULT_KEYWORD)
  })
})

describe('the keywords the interface offers', () => {
  it('are the ones both judges accept', () => {
    const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8')
    const desktop = [...read('crates/drover-voice/src/judge.rs').matchAll(/keyword: "([^"]+)",/g)].map((match) => match[1])
    const phone = [...read('src-tauri/android/KeywordJudge.kt').matchAll(/"([^"]+)" to Rules\(/g)].map((match) => match[1])
    expect(desktop).toEqual(KEYWORDS)
    expect(phone).toEqual(KEYWORDS)
  })
})

describe('listening for the keyword through the core', () => {
  it('says when the phone listens, then when the keyword is heard', async () => {
    const backend = core()
    let ready = false
    const heard = backend.keywordWatch('ok majordome', { ready: () => (ready = true) })
    await settle()
    expect(ready).toBe(true)
    expect(backend.calls).toEqual([['keyword_start', { keyword: 'ok majordome', live: backend.channels[0] }]])
    backend.channels[0].onmessage({ event: 'heard' })
    expect(await heard).toBe(true)
  })

  it('says no when it was stopped', async () => {
    const backend = core()
    const heard = backend.keywordWatch('ok majordome')
    await settle()
    backend.channels[0].onmessage({ event: 'left' })
    expect(await heard).toBe(false)
  })

  it('throws what the detector or the microphone did', async () => {
    const backend = core()
    const heard = backend.keywordWatch('ok majordome')
    await settle()
    backend.channels[0].onmessage({ event: 'keyword_microphone' })
    await expect(heard).rejects.toMatchObject({ code: 'keyword_microphone' })
    await expect(core({ code: 'keyword_denied' }).keywordWatch('ok majordome')).rejects.toMatchObject({ code: 'keyword_denied' })
  })

  it('tells the core to stop, and whether to forget the model', async () => {
    const backend = core()
    await backend.keywordStop(true)
    expect(backend.calls).toEqual([['keyword_stop', { forget: true }]])
  })
})
