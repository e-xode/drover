;(() => {
  const KEYS_HOLD_MS = 60000
  const LIST_HOLD_MS = 120000
  const LOOK_EVERY_MS = 500
  const SHOWN_WITHIN_MS = 30000
  const CLOSED_AFTER_MS = 500
  const LANGUAGE_CHOSEN = 'drover.tour.language'
  const TRANSCRIBER = '.voice:first-child .voice__row:first-child .choice'
  const STILL_MARKS = [
    '.state-mark--waiting .app-icon__ink, .state-mark--failed .app-icon__ink { stroke-dashoffset: 0 !important; transition: none !important; }',
    '.state-mark--waiting .app-icon__spot, .state-mark--failed .app-icon__spot { opacity: 1 !important; transition: none !important; }',
    '.state-mark--working .app-icon__lit { opacity: 1 !important; transition: none !important; }'
  ]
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

  const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

  async function shown(selector) {
    const end = Date.now() + SHOWN_WITHIN_MS
    while (!document.querySelector(selector)) {
      if (Date.now() >= end) {
        throw new Error(`not shown: ${selector}`)
      }
      await wait(LOOK_EVERY_MS)
    }
    return document.querySelector(selector)
  }

  async function press(selector) {
    const found = await shown(selector)
    found.click()
  }

  async function pressAfter(selector, hold) {
    await shown(selector)
    await wait(hold)
    await press(selector)
  }

  function holdMarksStill() {
    const rules = document.createElement('style')
    rules.textContent = STILL_MARKS.join('\n')
    document.documentElement.append(rules)
  }

  async function chooseLanguage() {
    const { invoke } = window.__TAURI_INTERNALS__
    const { language } = await invoke('settings_get')
    await invoke('settings_language', { language: language === 'en' ? 'fr' : 'en' })
    sessionStorage.setItem(LANGUAGE_CHOSEN, 'yes')
    location.reload()
  }

  async function turnVoiceOff() {
    await press('.sidebar__settings')
    await press('#settings-family-voice')
    await shown(`${TRANSCRIBER} + .choice`)
    await press(TRANSCRIBER)
    await shown(`${TRANSCRIBER}:first-child[aria-pressed="true"]`)
    await press('.settings__header > button:last-child')
    await wait(CLOSED_AFTER_MS)
    document.activeElement?.blur()
  }

  async function tour() {
    holdMarksStill()
    if (sessionStorage.getItem('drover.demo')) {
      await turnVoiceOff()
      await pressAfter('button.session', LIST_HOLD_MS)
    } else if (sessionStorage.getItem(LANGUAGE_CHOSEN)) {
      await pressAfter('.key-gate__demo', KEYS_HOLD_MS)
    } else {
      await chooseLanguage()
    }
  }

  window.addEventListener('error', (event) => show(event.message || `not loaded: ${event.target?.src || event.target?.href}`), true)
  window.addEventListener('unhandledrejection', (event) => show(event.reason?.message ?? String(event.reason)))

  tour()
})()
