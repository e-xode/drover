import { createSSRApp, effectScope, ref } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { describe, expect, it } from 'vitest'
import BaseDialog from '../../src/components/BaseDialog.vue'
import PromptSpot from '../../src/components/PromptSpot.vue'
import { i18n } from '../../src/i18n'
import { paneCovered, useCover } from '../../src/shared/overlays'
import { controlPlace, controlStyle, keepsControl } from '../../src/shared/promptControl'

const SPOT = { top: 500, right: 46, patch: null }
const FLAGS = [false, true]

const rendered = (component, props) => renderToString(createSSRApp(component, props).use(i18n))

describe('the control on the prompt', () => {
  it('is there, with a place, whenever a dictation records', () => {
    for (const asks of FLAGS) {
      for (const lingering of [null, SPOT]) {
        expect(keepsControl({ listening: true, asks, lingering })).toBe(true)
        for (const spot of [null, SPOT]) {
          for (const last of [null, SPOT]) {
            expect(controlPlace({ held: null, spot, last, recording: true })).not.toBeNull()
          }
        }
      }
    }
  })

  it('leaves a question of the agent alone when nothing is being dictated', () => {
    expect(keepsControl({ listening: false, asks: true, lingering: null })).toBe(false)
    expect(controlPlace({ held: null, spot: null, last: SPOT, recording: false })).toBeNull()
  })

  it('draws the square that stops, even with no prompt ever found', async () => {
    const html = await rendered(PromptSpot, { spot: null, listening: true, recording: true })
    expect(html).toContain('prompt-spot--recording')
    expect(html).toContain('prompt-spot--corner')
    expect(html).toContain('aria-label="Stop dictating"')
    expect(html).not.toContain('disabled')
    expect(await rendered(PromptSpot, { spot: null, listening: true, recording: false })).not.toContain('<button')
  })

  it('keeps a remembered place inside a screen that has turned, and a found one as it is', () => {
    const remembered = controlPlace({ held: null, spot: null, last: SPOT, recording: true })
    expect(controlStyle(remembered)).toEqual({ top: 'min(500px, calc(100% - 48px))', right: 'min(46px, calc(100% - 48px))' })
    expect(controlStyle(controlPlace({ held: null, spot: SPOT, last: SPOT, recording: true }))).toEqual({ top: '500px', right: '46px' })
    expect(controlStyle(controlPlace({ held: null, spot: null, last: null, recording: true }))).toEqual({})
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
