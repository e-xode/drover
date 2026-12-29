export function createBackStack(history, view, defer = (job) => setTimeout(job, 0)) {
  const layers = []
  let entries = history.state?.droverBack || 0
  let travelling = false
  let scheduled = false

  function settle() {
    scheduled = false
    if (travelling) {
      return
    }
    while (entries < layers.length) {
      entries += 1
      history.pushState({ droverBack: entries }, '')
    }
    if (entries > layers.length) {
      travelling = true
      history.go(layers.length - entries)
      entries = layers.length
    }
  }

  function schedule() {
    if (!scheduled) {
      scheduled = true
      defer(settle)
    }
  }

  function topmost() {
    return layers.reduce((top, layer) => (!top || layer.rank >= top.rank ? layer : top), null)
  }

  view.addEventListener('popstate', () => {
    if (travelling) {
      travelling = false
      schedule()
      return
    }
    if (entries === 0) {
      return
    }
    entries -= 1
    const top = topmost()
    if (top) {
      layers.splice(layers.indexOf(top), 1)
      top.close()
    }
    schedule()
  })

  if (entries > 0) {
    schedule()
  }

  return {
    add(rank, close) {
      const layer = { rank, close }
      layers.push(layer)
      schedule()
      return () => {
        const at = layers.indexOf(layer)
        if (at !== -1) {
          layers.splice(at, 1)
          schedule()
        }
      }
    }
  }
}
