import assert from 'node:assert/strict'
import { after, before, describe, it } from 'node:test'
import { chromium } from 'playwright-core'
import { preview } from 'vite'

const PHONE = { width: 390, height: 800 }
const WITH_KEYBOARD = { width: 390, height: 460 }
const PROMPT_OUT_OF_VIEW = { width: 390, height: 150 }
const GUARD_MS = 650
const SETTLE_MS = 400
const WAIT_MS = 8000
const STEP_MS = 50
const ABOVE_THE_BAR_PX = 6
const DICTATED = 'run the tests again, then show me the diff'

const own = process.env.DROVER_BROWSER
let server = null
let browser = null

const squeezed = (text) => text.replace(/\s+/g, '')

async function phone() {
  const context = await browser.newContext({ viewport: PHONE, hasTouch: true, isMobile: true, deviceScaleFactor: 2, locale: 'en-US' })
  const page = await context.newPage()
  const failures = []
  page.on('pageerror', (error) => failures.push(error.message))
  const active = '.session-pane__view:visible'
  const terminal = page.locator(`${active} .terminal-pane__screen`)
  const field = page.locator(`${active} .xterm-helper-textarea`)
  const bar = page.locator('.control-bar')
  const mic = page.locator('.control-bar__mic')
  const arrow = page.locator('.control-bar__send')

  async function until(read, wanted, what) {
    const end = Date.now() + WAIT_MS
    let found = await read()
    while (!wanted(found)) {
      assert.ok(Date.now() < end, `${what}, found: ${JSON.stringify(found)}`)
      await page.waitForTimeout(STEP_MS)
      found = await read()
    }
  }

  const screen = async () => squeezed((await page.locator(`${active} .xterm-rows > div`).allTextContents()).join(''))
  const shows = (text, what) => until(screen, (found) => found.includes(squeezed(text)), what)
  const sent = async () => (await screen()).includes(squeezed(`> ${DICTATED}`))
  const keyboard = () => field.evaluate((area) => (area.inputMode === 'none' ? 'closed' : 'asked for'))
  const arrowState = () =>
    arrow.evaluateAll(([button]) => {
      if (!button) {
        return 'absent'
      }
      return button.disabled ? 'greyed' : 'ready'
    })
  const arrowBecomes = (state) => until(arrowState, (found) => found === state, `the send arrow should be ${state}`)
  const keyboardIs = (state) => until(keyboard, (found) => found === state, `the phone keyboard should be ${state}`)

  async function middleOf(locator) {
    const { x, y, width, height } = await locator.boundingBox()
    return { x: x + width / 2, y: y + height / 2 }
  }

  async function touchAt({ x, y }) {
    await page.touchscreen.tap(x, y)
  }

  async function resize(size) {
    await page.setViewportSize(size)
    await page.waitForTimeout(SETTLE_MS)
  }

  await page.goto(`${server.resolvedUrls.local[0]}?lang=en`)
  await page.locator('.session', { hasText: 'api' }).first().tap()
  await shows('Welcome to Claude Code', 'the terminal should be drawn')

  return {
    page,
    terminal,
    bar,
    mic,
    arrow,
    failures,
    shows,
    sent,
    keyboard,
    keyboardIs,
    arrowState,
    arrowBecomes,
    middleOf,
    touchAt,
    resize,
    async dictate() {
      await page.waitForTimeout(GUARD_MS)
      await mic.tap()
      await until(() => mic.getAttribute('aria-label'), (found) => found === 'Stop dictating', 'the dictation should be recording')
      await page.waitForTimeout(GUARD_MS)
      await mic.tap()
      await shows(`❯ ${DICTATED}`, 'the dictated message should be in the prompt')
      await arrowBecomes('ready')
      await page.waitForTimeout(GUARD_MS)
    },
    async delivered() {
      await until(sent, Boolean, 'the message should be sent')
      await arrowBecomes('absent')
    },
    async nothingSent() {
      await page.waitForTimeout(SETTLE_MS)
      assert.equal(await sent(), false, 'nothing should be sent')
    }
  }
}

describe('the bottom bar of a phone, against its keyboard', { timeout: 120000 }, () => {
  before(async () => {
    server = await preview({ logLevel: 'error', preview: { port: 4317, strictPort: false, host: '127.0.0.1' } })
    browser = await chromium.launch({ executablePath: own, channel: own ? undefined : 'chrome', args: ['--disable-3d-apis'] })
  })

  after(async () => {
    await browser?.close()
    await server?.close()
  })

  async function walk(story) {
    const app = await phone()
    try {
      await story(app)
      assert.deepEqual(app.failures, [])
    } finally {
      await app.page.context().close()
    }
  }

  it('dictates and sends without ever asking for the phone keyboard', () =>
    walk(async (app) => {
      assert.equal(await app.keyboard(), 'closed')
      await app.dictate()
      assert.equal(await app.keyboard(), 'closed')
      await app.arrow.tap()
      await app.delivered()
      assert.equal(await app.keyboard(), 'closed')
    }))

  it('sends when the finger lands just above the arrow', () =>
    walk(async (app) => {
      await app.dictate()
      const { x } = await app.middleOf(app.arrow)
      const { y } = await app.bar.boundingBox()
      await app.touchAt({ x, y: y - ABOVE_THE_BAR_PX })
      await app.delivered()
      assert.equal(await app.keyboard(), 'closed')
    }))

  it('sends nothing when the finger slides off the arrow', () =>
    walk(async (app) => {
      await app.dictate()
      const from = await app.middleOf(app.arrow)
      const finger = await app.page.context().newCDPSession(app.page)
      const touch = (type, touchPoints) => finger.send('Input.dispatchTouchEvent', { type, touchPoints })
      await touch('touchStart', [from])
      await touch('touchMove', [{ x: from.x, y: from.y - 80 }])
      await touch('touchEnd', [])
      await app.nothingSent()
      assert.equal(await app.arrowState(), 'ready')
      assert.equal(await app.keyboard(), 'closed')
    }))

  it('keeps the arrow while the dictated message is corrected', () =>
    walk(async (app) => {
      await app.dictate()
      await app.terminal.tap()
      await app.keyboardIs('asked for')
      await app.page.keyboard.type(' now')
      await app.shows(`${DICTATED} now`, 'the correction should be in the prompt')
      await app.arrowBecomes('ready')
      await app.arrow.tap()
      await app.delivered()
      await app.shows(`> ${DICTATED} now`, 'the corrected message should be the one sent')
    }))

  it('drops the arrow once the message is erased', () =>
    walk(async (app) => {
      await app.dictate()
      await app.terminal.tap()
      await app.keyboardIs('asked for')
      for (let left = DICTATED.length; left > 0; left -= 1) {
        await app.page.keyboard.press('Backspace')
      }
      await app.arrowBecomes('absent')
    }))

  it('leaves a hidden keyboard hidden, and the arrow still sends', () =>
    walk(async (app) => {
      await app.dictate()
      await app.terminal.tap()
      await app.keyboardIs('asked for')
      await app.resize(WITH_KEYBOARD)
      await app.resize(PHONE)
      await app.keyboardIs('closed')
      await app.arrowBecomes('ready')
      await app.arrow.tap()
      await app.delivered()
      assert.equal(await app.keyboard(), 'closed')
    }))

  it('greys the arrow while the prompt is out of view, without asking for the keyboard', () =>
    walk(async (app) => {
      await app.dictate()
      await app.resize(PROMPT_OUT_OF_VIEW)
      await app.arrowBecomes('greyed')
      await app.touchAt(await app.middleOf(app.arrow))
      await app.page.waitForTimeout(SETTLE_MS)
      assert.equal(await app.keyboard(), 'closed')
      await app.resize(PHONE)
      await app.arrowBecomes('ready')
      await app.nothingSent()
      await app.arrow.tap()
      await app.delivered()
    }))

  it('opens the phone keyboard from the Drover keys only when asked to', () =>
    walk(async (app) => {
      await app.page.locator('.control-bar__keys').tap()
      const key = (name) => app.page.locator('.key-bar__key', { hasText: name }).first()
      await key('Tab').tap()
      await key('↑').tap()
      assert.equal(await app.keyboard(), 'closed')
      await key('Ctrl').tap()
      await app.page.waitForTimeout(GUARD_MS)
      await key('abc').tap()
      await app.keyboardIs('asked for')
    }))
})
