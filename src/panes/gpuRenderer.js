const SOFTWARE_RENDERER = /swiftshader|llvmpipe|softpipe|software|basic render/i

let hardware = null

export function hasHardwareWebgl(canvas = document.createElement('canvas')) {
  const context = canvas.getContext('webgl2', { failIfMajorPerformanceCaveat: true })
  if (!context) {
    return false
  }
  const details = context.getExtension('WEBGL_debug_renderer_info')
  const name = details ? String(context.getParameter(details.UNMASKED_RENDERER_WEBGL)) : ''
  context.getExtension('WEBGL_lose_context')?.loseContext()
  return !SOFTWARE_RENDERER.test(name)
}

function probeOnce() {
  if (hardware === null) {
    hardware = hasHardwareWebgl()
  }
  return hardware
}

function loadAddon() {
  return import('@xterm/addon-webgl').then((module) => new module.WebglAddon())
}

function disposeQuietly(addon) {
  try {
    addon?.dispose()
  } catch (err) {
    console.error(err)
  }
}

export function createGpuRenderer(terminal, mode, { probe = probeOnce, load = loadAddon, onLost = () => {} } = {}) {
  let addon = null
  let wanted = false
  let pending = null
  let failed = false

  function drop() {
    const current = addon
    addon = null
    disposeQuietly(current)
  }

  async function loadAndAttach() {
    let loaded = null
    try {
      if (probe()) {
        loaded = await load()
        if (wanted) {
          loaded.onContextLoss(() => {
            drop()
            onLost()
          })
          terminal.loadAddon(loaded)
          addon = loaded
        } else {
          disposeQuietly(loaded)
        }
      }
    } catch (err) {
      console.error(err)
      failed = true
      hardware = false
      disposeQuietly(loaded)
    }
  }

  return {
    attach() {
      wanted = true
      if (mode === 'dom' || failed || addon) {
        return Promise.resolve()
      }
      pending ||= loadAndAttach().finally(() => {
        pending = null
      })
      return pending
    },
    release() {
      wanted = false
      drop()
    },
    isActive: () => Boolean(addon),
    isPending: () => Boolean(pending)
  }
}
