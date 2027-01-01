import { execFileSync } from 'node:child_process'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

export const APPLICATION = 'net.e_xode.drover'
export const LANGUAGES = ['en', 'fr']
const SCREEN_SIZE = '1080x2400'
const DEVTOOLS_PORT = 9222
const PNG_SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a])
const LOOK_EVERY_MS = 500
const SHOWN_WITHIN_MS = 60000
const OFFLINE_WITHIN_MS = 180000
const ANSWER_WITHIN_MS = 15000
const SETTLE_MS = 3000

const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
const demoMode = (command) => `am broadcast -a com.android.systemui.demo -e command ${command}`

export const PHONE_SETUP = [
  'settings put global hide_error_dialogs 1',
  'settings put global window_animation_scale 0',
  'settings put global transition_animation_scale 0',
  'settings put global animator_duration_scale 0',
  'cmd uimode night yes',
  'svc power stayon true',
  'input keyevent KEYCODE_WAKEUP',
  'wm dismiss-keyguard',
  'locksettings set-pin 1234',
  'settings put global sysui_demo_allowed 1',
  demoMode('enter'),
  demoMode('clock -e hhmm 0941'),
  demoMode('battery -e level 100 -e plugged false'),
  demoMode('network -e wifi show -e level 4 -e fully true'),
  demoMode('network -e mobile hide'),
  demoMode('notifications -e visible false')
]

export function captureName(screen, language) {
  return `android-${screen}-${language}.png`
}

export function isPng(image) {
  return image.subarray(0, PNG_SIGNATURE.length).equals(PNG_SIGNATURE)
}

export function offersTheScreenLock(text, messages) {
  return [messages.key.offerTitle, messages.key.offerLock].every((line) => text.includes(line)) && !text.includes(messages.key.noLockIntro)
}

export async function until(what, look, { within = SHOWN_WITHIN_MS, every = LOOK_EVERY_MS, seen = async () => '' } = {}) {
  const end = Date.now() + within
  let failure = ''
  for (;;) {
    try {
      const found = await look()
      if (found) {
        return found
      }
    } catch (err) {
      failure = err.message
    }
    if (Date.now() >= end) {
      throw new Error(`${what} did not show. ${failure}\n${await seen()}`)
    }
    await pause(every)
  }
}

function sessionShown(messages) {
  return `(() => {
    const shown = (items) => [...items].find((item) => item.getClientRects().length)
    const pane = shown(document.querySelectorAll('.session-pane'))
    const view = pane && shown(pane.querySelectorAll('.session-pane__view'))
    return Boolean(
      view &&
      !document.querySelector('.app--menu-open') &&
      document.querySelector('.session--selected .session__name')?.textContent === ${JSON.stringify(messages.demo.sessions.shop)} &&
      pane.querySelector('.tab--active .tab__title')?.textContent === ${JSON.stringify(`${messages.kinds.claude} 1`)} &&
      view.querySelector('.xterm') &&
      !view.querySelector('.terminal-pane__veil, .terminal-pane__waiting')
    )
  })()`
}

export async function captureScreens(language, messages, page, capture) {
  const seen = () => page.evaluate('document.body.innerText').catch((err) => err.message)
  const shows = (what, expression, within) => until(what, () => page.evaluate(expression), { within, seen })

  await shows('the first screen', `Boolean(window.__TAURI_INTERNALS__ && document.querySelector('.key-gate__demo'))`)
  await page.evaluate(`(async () => {
    await window.__TAURI_INTERNALS__.invoke('settings_language', { language: ${JSON.stringify(language)} })
    await window.__TAURI_INTERNALS__.invoke('theme_choose', { name: 'night' })
    window.__droverLeft = true
    setTimeout(() => location.reload())
  })()`)
  const keyScreen = `!window.__droverLeft && document.querySelector('.key-gate__demo') ? document.body.innerText : ''`
  await until('the key screen of a phone with a screen lock', async () => offersTheScreenLock(await page.evaluate(keyScreen), messages), { seen })
  await capture('keys')

  await page.evaluate(`document.querySelector('.key-gate__demo').click()`)
  await shows('the list with the sleeping laptop offline', `Boolean(document.querySelector('.demo-banner') && document.querySelector('.app--menu-open .machine__offline'))`, OFFLINE_WITHIN_MS)
  await capture('list')

  await page.evaluate(`[...document.querySelectorAll('button.session')].find((row) => row.querySelector('.session__name').textContent === ${JSON.stringify(messages.demo.sessions.shop)}).click()`)
  await shows('the Claude tab of the first session', sessionShown(messages))
  await capture('session')
}

function adb(...asked) {
  return execFileSync('adb', asked, { maxBuffer: 64 * 1024 * 1024, timeout: ANSWER_WITHIN_MS * 4 })
}

function shell(command) {
  return adb('shell', command).toString().trim()
}

function preparePhone() {
  const size = shell('wm size')
  if (!size.includes(SCREEN_SIZE)) {
    throw new Error(`the screen of the phone is not ${SCREEN_SIZE}: ${size}`)
  }
  PHONE_SETUP.forEach(shell)
}

function opened(socket) {
  return new Promise((resolve, reject) => {
    socket.addEventListener('open', resolve, { once: true })
    socket.addEventListener('error', () => reject(new Error('the web view refused the connection')), { once: true })
  })
}

function evaluator(socket) {
  const waiting = new Map()
  let sent = 0
  socket.addEventListener('message', ({ data }) => {
    const answer = JSON.parse(data)
    waiting.get(answer.id)?.(answer)
  })
  return (expression) =>
    new Promise((resolve, reject) => {
      const id = (sent += 1)
      const late = setTimeout(() => reject(new Error('the web view did not answer')), ANSWER_WITHIN_MS)
      waiting.set(id, ({ result, error }) => {
        clearTimeout(late)
        waiting.delete(id)
        const thrown = result?.exceptionDetails
        const failure = error?.message ?? thrown?.exception?.description ?? thrown?.text
        if (failure) {
          reject(new Error(failure))
        } else {
          resolve(result.result.value)
        }
      })
      socket.send(JSON.stringify({ id, method: 'Runtime.evaluate', params: { expression, awaitPromise: true, returnByValue: true } }))
    })
}

async function connect() {
  const pid = await until('the process of Drover', () => shell(`pidof ${APPLICATION}`).split(/\s+/)[0])
  adb('forward', `tcp:${DEVTOOLS_PORT}`, `localabstract:webview_devtools_remote_${pid}`)
  const target = await until('the web view of Drover', async () => {
    const answer = await fetch(`http://127.0.0.1:${DEVTOOLS_PORT}/json/list`, { signal: AbortSignal.timeout(ANSWER_WITHIN_MS) })
    return (await answer.json()).find((item) => item.url.includes('tauri.localhost'))
  })
  const socket = new WebSocket(target.webSocketDebuggerUrl)
  await opened(socket)
  return { evaluate: evaluator(socket), close: () => socket.close() }
}

async function save(page, file) {
  await pause(SETTLE_MS)
  const focus = shell('dumpsys window')
    .split('\n')
    .filter((line) => line.includes('mCurrentFocus'))
    .join(' ')
  const keyboard = shell('dumpsys input_method').includes('mInputShown=true')
  if (!focus.includes(APPLICATION) || keyboard) {
    const text = await page.evaluate('document.body.innerText')
    throw new Error(`not captured, ${keyboard ? 'the keyboard is shown' : `Drover is not in front: ${focus.trim()}`}\n${text}`)
  }
  const image = adb('exec-out', 'screencap', '-p')
  if (!isPng(image)) {
    throw new Error(`the phone gave no PNG for ${file}`)
  }
  writeFileSync(file, image)
}

async function main(folder) {
  if (!folder) {
    throw new Error('usage: node scripts/android-captures.mjs <folder>')
  }
  mkdirSync(folder, { recursive: true })
  preparePhone()
  for (const language of LANGUAGES) {
    const messages = JSON.parse(readFileSync(new URL(`../src/i18n/${language}.json`, import.meta.url), 'utf8'))
    shell(`pm clear ${APPLICATION}`)
    shell(`am start -W -n ${APPLICATION}/.MainActivity`)
    const page = await connect()
    try {
      await captureScreens(language, messages, page, (screen) => save(page, join(folder, captureName(screen, language))))
    } finally {
      page.close()
    }
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  await main(process.argv[2])
}
