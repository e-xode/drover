import { describe, expect, it, vi } from 'vitest'
import { createWriteQueue } from '../../src/shared/writeQueue'

function bytes(text) {
  return new TextEncoder().encode(text)
}

function slowSender() {
  const sent = []
  const waiting = []
  const send = (batch) => {
    sent.push(new TextDecoder().decode(batch))
    return new Promise((resolve, reject) => waiting.push({ resolve, reject }))
  }
  return { sent, send, next: () => waiting.shift() }
}

async function settled() {
  await new Promise((resolve) => setTimeout(resolve, 0))
}

describe('write queue', () => {
  it('sends the first keystroke at once', () => {
    const { sent, send } = slowSender()
    createWriteQueue(send).push(bytes('a'))
    expect(sent).toEqual(['a'])
  })

  it('keeps the order and groups what was typed while a send was under way', async () => {
    const { sent, send, next } = slowSender()
    const queue = createWriteQueue(send)
    queue.push(bytes('a'))
    queue.push(bytes('b'))
    queue.push(bytes('c'))
    expect(sent).toEqual(['a'])
    next().resolve()
    await settled()
    expect(sent).toEqual(['a', 'bc'])
    next().resolve()
    await settled()
    queue.push(bytes('d'))
    expect(sent).toEqual(['a', 'bc', 'd'])
  })

  it('says when everything typed has left, so that the terminal is closed after it', async () => {
    const { sent, send, next } = slowSender()
    const queue = createWriteQueue(send)
    await queue.whenEmpty(1000)
    queue.push(bytes('a'))
    queue.push(bytes('b'))
    let empty = false
    queue.whenEmpty(1000).then(() => (empty = true))
    next().resolve()
    await settled()
    expect(empty).toBe(false)
    expect(sent).toEqual(['a', 'b'])
    next().resolve()
    await settled()
    expect(empty).toBe(true)
  })

  it('stops waiting for a send that never returns', async () => {
    vi.useFakeTimers()
    const { send } = slowSender()
    const queue = createWriteQueue(send)
    queue.push(bytes('a'))
    let released = false
    queue.whenEmpty(2000).then(() => (released = true))
    await vi.advanceTimersByTimeAsync(1999)
    expect(released).toBe(false)
    await vi.advanceTimersByTimeAsync(1)
    expect(released).toBe(true)
    vi.useRealTimers()
  })

  it('keeps waiting while a large paste is still leaving, piece by piece', async () => {
    vi.useFakeTimers()
    const { sent, send, next } = slowSender()
    const queue = createWriteQueue(send)
    queue.push(bytes('a'.repeat(32 * 1024) + 'b'.repeat(32 * 1024) + 'c'))
    let released = false
    queue.whenEmpty(2000).then(() => (released = true))
    for (let piece = 0; piece < 2; piece += 1) {
      await vi.advanceTimersByTimeAsync(1500)
      next().resolve()
      await vi.advanceTimersByTimeAsync(0)
    }
    await vi.advanceTimersByTimeAsync(1999)
    expect(released).toBe(false)
    expect(sent.map((piece) => `${piece[0]}${piece.length}`)).toEqual(['a32768', 'b32768', 'c1'])
    next().resolve()
    await vi.advanceTimersByTimeAsync(0)
    expect(released).toBe(true)
    vi.useRealTimers()
  })

  it('drops the rest of a paste when one of its pieces fails', async () => {
    const reported = vi.spyOn(console, 'error').mockImplementation(() => {})
    const { sent, send, next } = slowSender()
    const queue = createWriteQueue(send)
    queue.push(bytes('a'.repeat(32 * 1024) + 'b'))
    queue.push(bytes('c'))
    next().reject(new Error('closed'))
    await settled()
    expect(sent.map((piece) => piece[0])).toEqual(['a', 'c'])
    expect(reported).toHaveBeenCalledTimes(1)
    reported.mockRestore()
  })

  it('reports a failed send and goes on with the next one', async () => {
    const reported = vi.spyOn(console, 'error').mockImplementation(() => {})
    const { sent, send, next } = slowSender()
    const queue = createWriteQueue(send)
    queue.push(bytes('a'))
    queue.push(bytes('b'))
    next().reject(new Error('closed'))
    await settled()
    expect(reported).toHaveBeenCalledTimes(1)
    expect(sent).toEqual(['a', 'b'])
    reported.mockRestore()
  })
})
