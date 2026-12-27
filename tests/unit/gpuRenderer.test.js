import { describe, expect, it, vi } from 'vitest'
import { createGpuRenderer, hasHardwareWebgl } from '../../src/panes/gpuRenderer'

function canvasWith(renderer) {
  const lost = vi.fn()
  const context = renderer && {
    getExtension: (name) => (name === 'WEBGL_debug_renderer_info' ? { UNMASKED_RENDERER_WEBGL: 1 } : { loseContext: lost }),
    getParameter: () => renderer
  }
  const asked = []
  return {
    asked,
    lost,
    getContext(kind, options) {
      asked.push([kind, options])
      return context || null
    }
  }
}

function addon() {
  const created = {
    disposed: false,
    lose: null,
    onContextLoss(listener) {
      created.lose = listener
    },
    dispose() {
      created.disposed = true
    }
  }
  return created
}

function terminal() {
  const loaded = []
  return { loaded, loadAddon: (item) => loaded.push(item) }
}

describe('graphics card renderer', () => {
  it('refuses a context the browser calls slow, and a software one by its name', () => {
    const refused = canvasWith(null)
    expect(hasHardwareWebgl(refused)).toBe(false)
    expect(refused.asked).toEqual([['webgl2', { failIfMajorPerformanceCaveat: true }]])
    expect(hasHardwareWebgl(canvasWith('ANGLE (Google, Vulkan 1.3.0 (SwiftShader Device (LLVM 16.0.0)), SwiftShader driver)'))).toBe(false)
    expect(hasHardwareWebgl(canvasWith('llvmpipe (LLVM 19.1, 256 bits)'))).toBe(false)
    expect(hasHardwareWebgl(canvasWith('Microsoft Basic Render Driver'))).toBe(false)
  })

  it('accepts a graphics card and gives the trial context back', () => {
    const canvas = canvasWith('ANGLE (Intel, Intel(R) Iris(R) Xe Graphics Direct3D11 vs_5_0 ps_5_0, D3D11)')
    expect(hasHardwareWebgl(canvas)).toBe(true)
    expect(canvas.lost).toHaveBeenCalledTimes(1)
  })

  it('draws with the graphics card only while the pane is shown', async () => {
    const screen = terminal()
    const made = addon()
    const renderer = createGpuRenderer(screen, 'auto', { probe: () => true, load: async () => made })
    await renderer.attach()
    expect(screen.loaded).toEqual([made])
    expect(renderer.isActive()).toBe(true)
    renderer.release()
    expect(made.disposed).toBe(true)
    expect(renderer.isActive()).toBe(false)
  })

  it('stays with the plain renderer when asked to, or without a graphics card', async () => {
    const load = vi.fn(async () => addon())
    const asked = createGpuRenderer(terminal(), 'dom', { probe: () => true, load })
    await asked.attach()
    const software = createGpuRenderer(terminal(), 'auto', { probe: () => false, load })
    await software.attach()
    expect(load).not.toHaveBeenCalled()
    expect(asked.isActive() || software.isActive()).toBe(false)
    expect(asked.isPending() || software.isPending()).toBe(false)
  })

  it('goes back to the plain renderer when the context is lost, and says so', async () => {
    const made = addon()
    const onLost = vi.fn()
    const renderer = createGpuRenderer(terminal(), 'auto', { probe: () => true, load: async () => made, onLost })
    await renderer.attach()
    made.lose()
    expect(made.disposed).toBe(true)
    expect(renderer.isActive()).toBe(false)
    expect(onLost).toHaveBeenCalledTimes(1)
  })

  it('disposes a renderer that cannot start and does not try again', async () => {
    const reported = vi.spyOn(console, 'error').mockImplementation(() => {})
    const made = addon()
    const load = vi.fn(async () => made)
    const screen = {
      loadAddon() {
        throw new Error('WebGL2 not supported')
      }
    }
    const renderer = createGpuRenderer(screen, 'auto', { probe: () => true, load })
    await renderer.attach()
    expect(renderer.isActive()).toBe(false)
    expect(made.disposed).toBe(true)
    renderer.release()
    await renderer.attach()
    await renderer.attach()
    expect(load).toHaveBeenCalledTimes(1)
    expect(reported).toHaveBeenCalledTimes(1)
    reported.mockRestore()
  })

  it('gives one answer to two requests made while it loads', async () => {
    const screen = terminal()
    let finish
    const renderer = createGpuRenderer(screen, 'auto', { probe: () => true, load: () => new Promise((resolve) => (finish = resolve)) })
    const first = renderer.attach()
    renderer.release()
    const second = renderer.attach()
    expect(renderer.isPending()).toBe(true)
    finish(addon())
    await Promise.all([first, second])
    expect(screen.loaded).toHaveLength(1)
    expect(renderer.isPending()).toBe(false)
  })

  it('does not attach to a pane hidden while the renderer was loading', async () => {
    const screen = terminal()
    let finish
    const renderer = createGpuRenderer(screen, 'auto', { probe: () => true, load: () => new Promise((resolve) => (finish = resolve)) })
    const attaching = renderer.attach()
    renderer.release()
    const made = addon()
    finish(made)
    await attaching
    expect(screen.loaded).toEqual([])
    expect(made.disposed).toBe(true)
  })
})
