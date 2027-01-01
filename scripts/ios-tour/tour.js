;(() => {
  const HOLD_MS = 60000
  const LOOK_EVERY_MS = 500
  const report = document.createElement('pre')
  Object.assign(report.style, {
    position: 'fixed',
    left: '0',
    right: '0',
    bottom: '0',
    maxHeight: '40%',
    overflow: 'auto',
    margin: '0',
    padding: '16px 16px 48px',
    whiteSpace: 'pre-wrap',
    background: 'Canvas',
    color: 'CanvasText',
    zIndex: '2147483647'
  })

  function show(message) {
    report.append(`${message}\n`)
    document.documentElement.append(report)
  }

  function pressWhenShown(selector) {
    const looking = setInterval(() => {
      if (!document.querySelector(selector)) {
        return
      }
      clearInterval(looking)
      setTimeout(() => document.querySelector(selector)?.click(), HOLD_MS)
    }, LOOK_EVERY_MS)
  }

  window.addEventListener('error', (event) => show(event.message || `not loaded: ${event.target?.src || event.target?.href}`), true)
  window.addEventListener('unhandledrejection', (event) => show(event.reason?.message ?? String(event.reason)))

  pressWhenShown(sessionStorage.getItem('drover.demo') ? 'button.session' : '.key-gate__demo')
})()
