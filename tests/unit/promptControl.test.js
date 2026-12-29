import { createSSRApp, effectScope, ref } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { describe, expect, it } from 'vitest'
import BaseDialog from '../../src/components/BaseDialog.vue'
import PromptSpot from '../../src/components/PromptSpot.vue'
import { i18n } from '../../src/i18n'
import { paneCovered, useCover } from '../../src/shared/overlays'
import { controlPlace, controlStyle, keepsControl, offersSend, patchStyle } from '../../src/shared/promptControl'

const SPOT = { top: 500, right: 46, patch: null }
const FLAGS = [false, true]

const rendered = (component, props) => renderToString(createSSRApp(component, props).use(i18n))

async function slotsOf(props) {
  const html = await rendered(PromptSpot, { spot: SPOT, ...props })
  return [...html.matchAll(/<(button|span class="prompt-spot__empty")[^>]*>/g)].map(([tag]) => /aria-label="([^"]+)"/.exec(tag)?.[1] ?? 'empty')
}

describe('the control on the prompt', () => {
  it('is there, with a place, whenever a dictation records', () => {
    for (const asks of FLAGS) {
      for (const lingering of [null, SPOT]) {
        expect(keepsControl({ listening: true, asks, lingering })).toBe(true)
        for (const spot of [null, SPOT]) {
          for (const last of [null, SPOT]) {
            expect(controlPlace({ spot, last, recording: true })).not.toBeNull()
          }
        }
      }
    }
  })

  it('leaves a question of the agent alone when nothing is being dictated', () => {
    expect(keepsControl({ listening: false, asks: true, lingering: null })).toBe(false)
    expect(controlPlace({ spot: null, last: SPOT, recording: false })).toBeNull()
  })

  it('draws the square that stops, even with no prompt ever found', async () => {
    const html = await rendered(PromptSpot, { spot: null, listening: true, recording: true })
    expect(html).toContain('prompt-spot__button--recording')
    expect(html).toContain('prompt-spot--corner')
    expect(html).toContain('aria-label="Stop dictating"')
    expect(html).not.toContain('disabled')
    expect(await rendered(PromptSpot, { spot: null, listening: true, recording: false })).not.toContain('<button')
  })

  it('keeps a remembered place inside a screen that has turned, and a found one as it is', () => {
    const remembered = controlPlace({ spot: null, last: SPOT, recording: true })
    expect(controlStyle(remembered)).toEqual({ top: 'min(500px, calc(100% - 48px))', right: 'min(46px, calc(100% - 48px))' })
    expect(controlStyle(controlPlace({ spot: SPOT, last: SPOT, recording: true }))).toEqual({ top: '500px', right: '46px' })
    expect(controlStyle(controlPlace({ spot: null, last: null, recording: true }))).toEqual({})
  })
})

describe('the two places of an agent tab', () => {
  it('has the mic at the edge while idle or starting', async () => {
    expect(await slotsOf({})).toEqual(['Dictate'])
    expect(await slotsOf({ listening: true })).toEqual(['Dictate'])
  })

  it('keeps the edge empty while dictating and while the words are on their way', async () => {
    expect(await slotsOf({ paired: true, listening: true, recording: true })).toEqual(['Stop dictating', 'empty'])
    expect(await slotsOf({ paired: true, listening: true })).toEqual(['Dictate', 'empty'])
    expect(await slotsOf({ paired: true })).toEqual(['Dictate', 'empty'])
  })

  it('puts the arrow at the edge once there is something to send, and not while listening', async () => {
    expect(await slotsOf({ sendable: true, paired: true })).toEqual(['Dictate', 'Send'])
    expect(await slotsOf({ sendable: true, paired: true, listening: true })).toEqual(['Dictate', 'empty'])
    expect(await slotsOf({ sendable: true, paired: true, listening: true, recording: true })).toEqual(['Stop dictating', 'empty'])
  })

  it('never puts the square where the arrow goes', async () => {
    for (const listening of FLAGS) {
      for (const recording of FLAGS) {
        for (const sendable of FLAGS) {
          const slots = await slotsOf({ paired: true, listening, recording, sendable })
          expect(slots).toHaveLength(2)
          expect(slots[1]).not.toBe('Stop dictating')
          expect(slots[0]).not.toBe('Send')
        }
      }
    }
  })

  it('cannot send twice, and greys the mic only when it cannot be used', async () => {
    const html = await rendered(PromptSpot, { spot: SPOT, sendable: true, sending: true })
    expect(html).toMatch(/disabled[^>]*aria-label="Send"/)
    expect(html).not.toMatch(/disabled[^>]*aria-label="Dictate"/)
    expect(html).toContain('prompt-spot__button--quiet')
  })

  it('is offered by the agents Drover starts only', () => {
    expect(['claude', 'opencode', 'bash', 'codex'].map(offersSend)).toEqual([true, true, false, false])
  })

  it('keeps a remembered pair inside the screen, and centres a patch that is not given a side', () => {
    expect(controlStyle({ top: 1, right: 2, adrift: true }, 2)).toEqual({ top: 'min(1px, calc(100% - 48px))', right: 'min(2px, calc(100% - 96px))' })
    expect(patchStyle({ width: 32, height: 15 })).toEqual({ width: '32px', height: '15px', right: '8px' })
    expect(patchStyle({ width: 80, height: 15, right: 8 })).toEqual({ width: '80px', height: '15px', right: '8px' })
  })
})

describe('what covers the session pane', () => {
  it('is counted until the last cover is gone', () => {
    const menu = ref(false)
    const app = effectScope()
    const dialog = effectScope()
    app.run(() => useCover(() => menu.value))
    expect(paneCovered.value).toBe(false)
    dialog.run(() => useCover())
    expect(paneCovered.value).toBe(true)
    dialog.stop()
    expect(paneCovered.value).toBe(false)
    app.stop()
  })

  it('includes every dialog', async () => {
    expect(paneCovered.value).toBe(false)
    await rendered(BaseDialog, { title: 'Example' })
    expect(paneCovered.value).toBe(true)
  })
})

describe('the mic under something that covers the pane', () => {
  it('is not offered, and stays while it listens', () => {
    expect(keepsControl({ listening: false, asks: false, lingering: null, covered: true })).toBe(false)
    expect(keepsControl({ listening: true, asks: false, lingering: null, covered: true })).toBe(true)
  })
})
