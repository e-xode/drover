import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick, ref } from 'vue'
import { useArrival } from '../../src/shared/arrival'

const STROKES = 4

function screen({ hidden = false, reduced = false } = {}) {
  vi.stubGlobal('document', { visibilityState: hidden ? 'hidden' : 'visible' })
  vi.stubGlobal('window', { matchMedia: () => ({ matches: reduced }) })
}

function mark(initialName, initialFinished = []) {
  const name = ref(initialName)
  const finished = ref(initialFinished)
  const { arriving, strokeEnded } = useArrival(
    () => name.value,
    () => finished.value,
    STROKES
  )
  async function becomes(nextName, nextFinished = finished.value) {
    name.value = nextName
    finished.value = nextFinished
    await nextTick()
  }
  function drawToTheEnd() {
    Array.from({ length: STROKES }, strokeEnded)
  }
  return { arriving, becomes, strokeEnded, drawToTheEnd }
}

describe('the finished mark, drawn once when a task really ends', () => {
  beforeEach(() => screen())
  afterEach(() => vi.unstubAllGlobals())

  it('is drawn when a tab finishes under a mark already shown', async () => {
    const { arriving, becomes, strokeEnded, drawToTheEnd } = mark('working')
    await becomes('done', ['tab@7'])
    expect(arriving.value).toBe(true)
    strokeEnded()
    expect(arriving.value).toBe(true)
    drawToTheEnd()
    expect(arriving.value).toBe(false)
  })

  it('is drawn to the end on the tab being looked at, which is seen at once', async () => {
    const { arriving, becomes, drawToTheEnd } = mark('working')
    await becomes('seen', ['tab@7'])
    expect(arriving.value).toBe(true)
    drawToTheEnd()
    expect(arriving.value).toBe(false)
  })

  it('keeps drawing when the tab is seen in the middle of the stroke', async () => {
    const { arriving, becomes, strokeEnded, drawToTheEnd } = mark('working')
    await becomes('done', ['tab@7'])
    strokeEnded()
    await becomes('seen')
    expect(arriving.value).toBe(true)
    drawToTheEnd()
    expect(arriving.value).toBe(false)
    await becomes('done')
    expect(arriving.value).toBe(false)
  })

  it('is not drawn again when a failed tab is closed beside a finished one', async () => {
    const { arriving, becomes } = mark('failed', ['other@3'])
    await becomes('done')
    expect(arriving.value).toBe(false)
    await becomes('seen')
    expect(arriving.value).toBe(false)
  })

  it('is not drawn when it appears finished, nor when the same list is read again', async () => {
    const { arriving, becomes } = mark('done', ['tab@7'])
    expect(arriving.value).toBe(false)
    await becomes('done', ['tab@7'])
    expect(arriving.value).toBe(false)
  })

  it('is drawn again when the same tab works and finishes once more', async () => {
    const { arriving, becomes, drawToTheEnd } = mark('seen', ['tab@7'])
    await becomes('working', [])
    await becomes('done', ['tab@9'])
    expect(arriving.value).toBe(true)
    drawToTheEnd()
    expect(arriving.value).toBe(false)
  })

  it('waits for nothing when a more urgent state hides the end of a tab', async () => {
    const { arriving, becomes } = mark('waiting')
    await becomes('waiting', ['tab@7'])
    expect(arriving.value).toBe(false)
    await becomes('done')
    expect(arriving.value).toBe(false)
  })

  it('stops when the mark leaves the finished state', async () => {
    const { arriving, becomes } = mark('working')
    await becomes('done', ['tab@7'])
    await becomes('working', [])
    expect(arriving.value).toBe(false)
  })

  it('is not drawn with reduced motion', async () => {
    screen({ reduced: true })
    const { arriving, becomes } = mark('working')
    await becomes('done', ['tab@7'])
    expect(arriving.value).toBe(false)
  })

  it('is not drawn while the window is hidden', async () => {
    screen({ hidden: true })
    const { arriving, becomes } = mark('working')
    await becomes('seen', ['tab@7'])
    expect(arriving.value).toBe(false)
  })
})
