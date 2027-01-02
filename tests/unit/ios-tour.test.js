import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { insertTour } from '../../scripts/ios-tour.mjs'

const ROOT = fileURLToPath(new URL('../..', import.meta.url))
const PAGE = '<head>\n    <script src="/theme-boot.js"></script>\n  </head>\n'
const OWN_FILES = ['.github/workflows/ios-simulator.yml', 'scripts/ios-tour.mjs', 'scripts/ios-tour/tour.js']

function filesUnder(folder) {
  return readdirSync(join(ROOT, folder), { recursive: true })
    .map((name) => join(folder, name))
    .filter((path) => statSync(join(ROOT, path)).isFile())
}

const TRANSCRIBER = '.voice:first-child .voice__row:first-child .choice'

function fakeApplication({ stored = {}, language = 'auto', missing = [] } = {}) {
  const pressed = []
  const asked = []
  const printed = []
  const listeners = {}
  const added = []
  const session = new Map(Object.entries(stored))
  const location = { reload: vi.fn() }
  const document = {
    createElement: () => ({ style: {}, append: (text) => printed.push(text) }),
    documentElement: { append: (element) => added.push(element) },
    activeElement: null,
    querySelector: (selector) => (missing.includes(selector) ? null : { click: () => pressed.push(selector) })
  }
  const window = {
    addEventListener: (name, listener) => (listeners[name] = listener),
    __TAURI_INTERNALS__: {
      invoke: async (command, args) => {
        asked.push([command, args])
        return { language }
      }
    }
  }
  const sessionStorage = { getItem: (key) => session.get(key) ?? null, setItem: (key, value) => session.set(key, value) }
  return { window, document, sessionStorage, location, pressed, asked, printed, listeners, session, added }
}

function startTour({ window, document, sessionStorage, location }) {
  const source = readFileSync(join(ROOT, 'scripts/ios-tour/tour.js'), 'utf8')
  const returned = source.replace('\n  tour()\n})()', '\n  return tour()\n})()')
  expect(returned).not.toBe(source)
  return new Function('window', 'document', 'sessionStorage', 'location', `return ${returned.replace(/^;/, '')}`)(window, document, sessionStorage, location)
}

describe('what the tour does in the application', () => {
  beforeEach(() => vi.useFakeTimers())
  afterEach(() => vi.useRealTimers())

  it.each([
    ['auto', 'en'],
    ['en', 'fr']
  ])('on a new launch with the language %s, sets %s through the application and reloads', async (before, after) => {
    const application = fakeApplication({ language: before })
    await startTour(application)
    expect(application.asked).toEqual([
      ['settings_get', undefined],
      ['settings_language', { language: after }]
    ])
    expect(application.location.reload).toHaveBeenCalledOnce()
    expect(application.session.has('drover.tour.language')).toBe(true)
    expect(application.pressed).toEqual([])
  })

  it('holds the state marks still, as a capture of the other screens does', async () => {
    const application = fakeApplication()
    await startTour(application)
    const rules = application.added.map((element) => element.textContent).join('')
    for (const mark of ['waiting', 'failed', 'working']) {
      expect(rules).toContain(`.state-mark--${mark} `)
    }
  })

  it('enters the demonstration once the language is set', async () => {
    const application = fakeApplication({ stored: { 'drover.tour.language': 'yes' } })
    const tour = startTour(application)
    await vi.advanceTimersByTimeAsync(60000)
    await tour
    expect(application.pressed).toEqual(['.key-gate__demo'])
    expect(application.asked).toEqual([])
  })

  it('turns voice to text off in the settings before it holds the list and opens a session', async () => {
    const application = fakeApplication({ stored: { 'drover.demo': '{}' } })
    const tour = startTour(application)
    const settings = ['.sidebar__settings', '#settings-family-voice', TRANSCRIBER, '.settings__header > button:last-child']
    await vi.advanceTimersByTimeAsync(60000)
    expect(application.pressed).toEqual(settings)
    await vi.advanceTimersByTimeAsync(90000)
    await tour
    expect(application.pressed).toEqual([...settings, 'button.session'])
  })

  it.each(['.sidebar__settings', `${TRANSCRIBER} + .choice`, 'button.session'])('says on the screen that %s never showed', async (selector) => {
    const application = fakeApplication({ stored: { 'drover.demo': '{}' }, missing: [selector] })
    const tour = startTour(application)
    const failed = expect(tour).rejects.toThrow(`not shown: ${selector}`)
    await vi.advanceTimersByTimeAsync(200000)
    await failed
    expect(application.pressed).not.toContain('button.session')
    application.listeners.unhandledrejection({ reason: new Error(`not shown: ${selector}`) })
    expect(application.printed).toEqual([`not shown: ${selector}\n`])
  })
})

describe('the tour of the demonstration in the iOS simulator', () => {
  let dist
  const page = () => readFileSync(join(dist, 'index.html'), 'utf8')

  beforeEach(() => {
    dist = mkdtempSync(join(tmpdir(), 'drover-ios-tour-'))
    writeFileSync(join(dist, 'index.html'), PAGE)
  })

  afterEach(() => rmSync(dist, { recursive: true, force: true }))

  it('adds its script to the built page, before the theme', () => {
    insertTour(dist)
    expect(page()).toBe('<head>\n    <script src="/ios-tour.js"></script>\n    <script src="/theme-boot.js"></script>\n  </head>\n')
    expect(readFileSync(join(dist, 'ios-tour.js'), 'utf8')).toBe(readFileSync(join(ROOT, 'scripts/ios-tour/tour.js'), 'utf8'))
  })

  it('changes nothing the second time', () => {
    insertTour(dist)
    const once = page()
    insertTour(dist)
    expect(page()).toBe(once)
  })

  it('fails when the page has no place for it', () => {
    writeFileSync(join(dist, 'index.html'), '<head></head>')
    expect(() => insertTour(dist)).toThrow('theme-boot.js')
    expect(existsSync(join(dist, 'ios-tour.js'))).toBe(false)
  })

  it('captures the list and a session in English and in French, the key screen kept out of publication', () => {
    const workflow = readFileSync(join(ROOT, '.github/workflows/ios-simulator.yml'), 'utf8')
    expect(workflow).toContain('for language in en fr; do')
    for (const name of ['ios-keys-$language-not-for-publication', 'ios-list-$language', 'ios-session-$language']) {
      expect(workflow).toContain(name)
    }
  })

  it('is named by nothing that builds what is released', () => {
    const others = [...filesUnder('.github/workflows'), ...filesUnder('scripts'), 'package.json', 'vite.config.js', 'src-tauri/tauri.conf.json', 'src-tauri/tauri.linux.conf.json'].filter((path) => !OWN_FILES.includes(path))
    expect(others).toContain('.github/workflows/installers.yml')
    expect(others.filter((path) => readFileSync(join(ROOT, path), 'utf8').includes('ios-tour'))).toEqual([])
  })
})
