import { readFileSync, readdirSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { APPLICATION, LANGUAGES, PHONE_SETUP, captureName, captureScreens, isPng, offersTheScreenLock, until } from '../../scripts/android-captures.mjs'
import en from '../../src/i18n/en.json'
import fr from '../../src/i18n/fr.json'

const ROOT = fileURLToPath(new URL('../..', import.meta.url))
const WORKFLOW = '.github/workflows/ios-simulator.yml'
const OWN_FILES = [WORKFLOW, 'scripts/android-captures.mjs']
const read = (path) => readFileSync(join(ROOT, path), 'utf8')

function filesUnder(folder) {
  return readdirSync(join(ROOT, folder), { recursive: true })
    .map((name) => join(folder, name))
    .filter((path) => statSync(join(ROOT, path)).isFile())
}

function fakePhone(keyScreen) {
  const done = []
  const page = {
    evaluate: async (expression) => {
      if (expression.includes('.click()')) {
        done.push(expression.includes('key-gate__demo') ? 'enter the demonstration' : 'open the session')
      }
      return expression.includes('document.body.innerText') ? keyScreen : true
    }
  }
  return { done, page, capture: async (screen) => done.push(screen) }
}

describe('the captures of the screens on a simulated Android phone', () => {
  afterEach(() => vi.useRealTimers())

  it('captures the key screen, then the list, then the session', async () => {
    const { done, page, capture } = fakePhone([en.key.offerTitle, en.key.offerLock].join('\n'))
    await captureScreens('en', en, page, capture)
    expect(done).toEqual(['keys', 'enter the demonstration', 'list', 'open the session', 'session'])
  })

  it('captures nothing on the key screen of a phone without a screen lock', async () => {
    vi.useFakeTimers()
    const { done, page, capture } = fakePhone([en.key.offerTitle, en.key.noLockIntro].join('\n'))
    const refused = expect(captureScreens('en', en, page, capture)).rejects.toThrow(/screen lock did not show[\s\S]*no screen lock/)
    await vi.advanceTimersByTimeAsync(120000)
    await refused
    expect(done).toEqual([])
  })

  it('dismisses the lock screen of the boot before setting the PIN', () => {
    const at = (command) => PHONE_SETUP.findIndex((line) => line.startsWith(command))
    expect(at('wm dismiss-keyguard')).toBeGreaterThanOrEqual(0)
    expect(at('wm dismiss-keyguard')).toBeLessThan(at('locksettings set-pin'))
  })

  it('names a file for each screen and language', () => {
    expect(LANGUAGES).toEqual(['en', 'fr'])
    expect(LANGUAGES.map((language) => captureName('session', language))).toEqual(['android-session-en.png', 'android-session-fr.png'])
  })

  it('drives the application that the Android build names', () => {
    expect(read('scripts/build-android.sh')).toContain(`\nPACKAGE=${APPLICATION}\n`)
    expect(read('scripts/build-android.sh')).toMatch(/^TARGET_SDK=\d+$/m)
  })

  it.each([en, fr])('takes only the key screen of a phone with a screen lock', ({ key }) => {
    const locked = [key.offerTitle, key.offerIntro, key.offerLock].join('\n')
    expect(offersTheScreenLock(locked, { key })).toBe(true)
    expect(offersTheScreenLock([key.offerTitle, key.noLockIntro, key.noLockPassphrase].join('\n'), { key })).toBe(false)
    expect(offersTheScreenLock(`${locked}\n${key.noLockIntro}`, { key })).toBe(false)
  })

  it('keeps only a PNG', () => {
    expect(isPng(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00]))).toBe(true)
    expect(isPng(Buffer.from('error: closed'))).toBe(false)
  })

  it('fails with what the page shows when a screen does not come', async () => {
    const waited = until('the list', async () => false, { within: 20, every: 5, seen: async () => 'another screen' })
    await expect(waited).rejects.toThrow(/the list did not show[\s\S]*another screen/)
  })

  it('is called by its workflow and by nothing that builds what is released', () => {
    expect(read(WORKFLOW)).toContain('node scripts/android-captures.mjs "$RUNNER_TEMP/android"')
    const others = [...filesUnder('.github/workflows'), ...filesUnder('scripts'), 'package.json', 'vite.config.js', 'src-tauri/tauri.conf.json', 'src-tauri/tauri.linux.conf.json'].filter((path) => !OWN_FILES.includes(path))
    expect(others).toContain('.github/workflows/installers.yml')
    expect(others.filter((path) => read(path).includes('android-captures'))).toEqual([])
  })
})
