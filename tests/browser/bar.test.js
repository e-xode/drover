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
const HELD_MS = 2300
const DESKTOP = { width: 1280, height: 800 }
const DICTATED = 'run the tests again, then show me the diff'

const own = process.env.DROVER_BROWSER
let server = null
let browser = null

const squeezed = (text) => text.replace(/\s+/g, '')

const HANDSET = { viewport: PHONE, hasTouch: true, isMobile: true, deviceScaleFactor: 2 }

async function opened({ device = HANDSET, query = 'lang=en', transcripts = 0 } = {}) {
  const context = await browser.newContext({ locale: 'en-US', ...device })
  if (transcripts) {
    await context.addInitScript((count) => {
      const kept = Array.from({ length: count }, (unused, index) => ({ id: index + 1, at: Date.now() - (count - index) * 1000, text: `kept sentence ${index + 1}` }))
      localStorage.setItem('drover.transcripts', JSON.stringify(kept))
    }, transcripts)
  }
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

  const dialog = page.getByRole('dialog', { name: 'Free listening on this tab' })
  const label = () => mic.getAttribute('aria-label')
  const labelBecomes = (wanted) => until(label, (found) => found === wanted, `the mic should read « ${wanted} »`)
  const has = (name) => mic.evaluate((button, wanted) => button.classList.contains(wanted), `control-bar__mic--${name}`)

  async function holdMic(during) {
    await page.waitForTimeout(GUARD_MS)
    const finger = await context.newCDPSession(page)
    const touch = (type, touchPoints) => finger.send('Input.dispatchTouchEvent', { type, touchPoints })
    await touch('touchStart', [await middleOf(mic)])
    await page.waitForTimeout(HELD_MS)
    await during()
    await touch('touchEnd', [])
    await finger.detach()
  }

  async function idle() {
    await page.waitForTimeout(SETTLE_MS)
    assert.deepEqual([await label(), await has('awake'), await has('recording')], ['Dictate', false, false])
  }

  async function resize(size) {
    await page.setViewportSize(size)
    await page.waitForTimeout(SETTLE_MS)
  }

  await page.goto(`${server.resolvedUrls.local[0]}?${query}`)
  const session = page.locator('.session', { hasText: 'api' }).first()
  await (device.hasTouch ? session.tap() : session.click())
  await shows('Welcome to Claude Code', 'the terminal should be drawn')

  const settings = page.getByRole('dialog', { name: 'Settings' })

  async function openSettings() {
    await page.waitForTimeout(GUARD_MS)
    if (device.hasTouch) {
      await page.locator(`.session-pane__menu:visible`).tap()
      await page.locator('.sidebar__settings').tap()
    } else {
      await page.locator('.sidebar__settings').click()
    }
    await settings.waitFor()
    await page.waitForTimeout(SETTLE_MS)
  }

  async function openTranscripts() {
    await openSettings()
    await page.getByRole('tab', { name: 'Dictation' }).tap()
    await page.locator('[data-opens="transcripts"]').tap()
    const transcripts = page.getByRole('tabpanel', { name: 'Transcripts' })
    await transcripts.waitFor()
    return transcripts
  }

  return {
    page,
    settings,
    openSettings,
    openTranscripts,
    dialog,
    labelBecomes,
    has,
    holdMic,
    idle,
    until,
    screen,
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

const phone = () => opened()

describe('the bottom bar of a phone, against its keyboard', { timeout: 120000 }, () => {
  before(async () => {
    server = await preview({ logLevel: 'error', preview: { port: 4317, strictPort: false, host: '127.0.0.1' } })
    browser = await chromium.launch({ executablePath: own, channel: own ? undefined : 'chrome', args: ['--disable-3d-apis'] })
  })

  after(async () => {
    await browser?.close()
    await server?.close()
  })

  async function walk(story, how) {
    const app = await (how ? opened(how) : phone())
    try {
      await story(app)
      assert.deepEqual(app.failures, [])
    } finally {
      await app.page.context().close()
    }
  }

  for (const [family, row, field, key] of [
    ['Dictation', 'dictationServer', '#voice-address', '#voice-key'],
    ['Spoken replies', 'replyServer', '#speech-address', '#speech-key']
  ]) {
    it(`keeps the saved key of « ${family} » when a half-typed address is left with Escape`, () =>
      walk(
        async (app) => {
          const { page } = app
          await app.openSettings()
          await page.getByRole('tab', { name: family }).click()
          const line = page.locator(`[data-opens="${row}"]`)
          await line.click()
          const address = page.locator(field)
          const kept = await address.inputValue()
          await address.fill('https://vo')
          await page.keyboard.press('Escape')
          await line.click()
          assert.equal(await address.inputValue(), kept)
          assert.equal(await page.locator(key).getAttribute('placeholder'), 'Saved')
        },
        { device: { viewport: DESKTOP }, query: 'lang=en&voice=server&speech=server' }
      ))
  }

  it('tries a new password after a refusal without asking about the host key again', () =>
    walk(
      async ({ page, until }) => {
        await page.getByRole('button', { name: 'Add a machine' }).click()
        const form = page.getByRole('dialog', { name: 'Add a machine' })
        const identity = page.getByRole('dialog', { name: 'Is it really your machine?' })
        const password = form.locator('[data-field="password"]')
        await form.getByLabel('Name', { exact: true }).fill('Bench')
        await form.getByLabel('Host name or address', { exact: true }).fill('refused.example.test')
        await form.getByLabel('User', { exact: true }).fill('dev')
        await form.locator('select').selectOption('+password')
        await password.fill('made-up password')
        await form.getByRole('button', { name: 'Continue' }).click()
        await identity.getByRole('button', { name: 'Trust this machine' }).click()
        await form.waitFor()
        await until(() => password.inputValue(), (found) => found === '', 'the refused password should be cleared')
        await password.fill('another made-up password')
        await form.getByRole('button', { name: 'Continue' }).click()
        await until(() => password.inputValue(), (found) => found === '', 'the second password should be tried at once')
        assert.equal(await identity.count(), 0)
      },
      { device: { viewport: DESKTOP }, query: 'lang=en' }
    ))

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

  async function startListening(app) {
    await app.holdMic(async () => assert.equal(await app.dialog.isVisible(), true))
    await app.page.waitForTimeout(GUARD_MS)
    await app.dialog.getByRole('button', { name: 'Start' }).tap()
    await app.labelBecomes('Stop free listening')
  }

  it('asks once, under the finger, before free listening, and records nothing at the release', () =>
    walk(async (app) => {
      await app.holdMic(async () => assert.equal(await app.dialog.isVisible(), true, 'the dialog should be there while the finger is down'))
      await app.page.waitForTimeout(SETTLE_MS)
      assert.equal(await app.dialog.isVisible(), true)
      await app.idle()
      await app.nothingSent()
    }))

  it('sends a sentence by itself and listens on, then starts under the finger without asking again', () =>
    walk(async (app) => {
      await startListening(app)
      await app.until(app.sent, Boolean, 'the sentence should be sent by itself')
      assert.deepEqual([await app.has('awake'), await app.has('recording')], [true, false])
      await app.page.waitForTimeout(GUARD_MS)
      await app.mic.tap()
      await app.idle()
      await app.holdMic(async () => {
        assert.equal(await app.dialog.count(), 0)
        assert.equal(await app.has('awake'), true, 'free listening should start under the finger')
      })
      await app.labelBecomes('Stop free listening')
      assert.equal(await app.has('recording'), false)
      await app.page.waitForTimeout(GUARD_MS)
      await app.mic.tap()
      await app.idle()
    }))

  it('reads the reply with the microphone closed, and a tap stops the voice before one ends the listening', () =>
    walk(
      async (app) => {
        await startListening(app)
        await app.labelBecomes('Stop the voice')
        assert.deepEqual([await app.has('awake'), await app.has('hushed')], [true, true])
        const before = await app.screen()
        await app.page.waitForTimeout(SETTLE_MS * 4)
        assert.equal(await app.screen(), before, 'nothing should be written while the voice speaks')
        await app.mic.tap()
        await app.labelBecomes('Stop free listening')
        await app.page.waitForTimeout(GUARD_MS)
        await app.mic.tap()
        await app.idle()
      },
      { query: 'lang=en&speech=device&reply=text' }
    ))

  it('keeps the red square for a short tap', () =>
    walk(async (app) => {
      await app.page.waitForTimeout(GUARD_MS)
      await app.mic.tap()
      await app.labelBecomes('Stop dictating')
      assert.deepEqual([await app.has('recording'), await app.has('awake')], [true, false])
      assert.equal(await app.dialog.count(), 0)
    }))

  it('keeps what was dictated where the settings show it, to copy or to erase once confirmed', () =>
    walk(async (app) => {
      await app.page.context().grantPermissions(['clipboard-read', 'clipboard-write'])
      await app.dictate()
      const transcripts = await app.openTranscripts()
      const texts = () => transcripts.locator('.transcripts__text').allTextContents()
      const button = (name) => transcripts.getByRole('button', { name, exact: true })
      await app.until(texts, (found) => found.join() === DICTATED, 'the dictated words should be listed')
      await button('Copy').tap()
      await app.until(() => transcripts.getByRole('status').textContent(), (found) => found.trim() === 'Copied', 'the copy should be announced')
      assert.equal(await app.page.evaluate(() => navigator.clipboard.readText()), DICTATED)
      await button('Erase all').tap()
      await button('Cancel').tap()
      assert.deepEqual(await texts(), [DICTATED])
      await button('Erase all').tap()
      assert.equal(await transcripts.getByText('Erase all transcripts?').isVisible(), true)
      await button('Erase').tap()
      await app.until(() => transcripts.getByText('No transcript in the last 24 hours.').count(), (found) => found === 1, 'the list should be empty')
      assert.equal(await app.page.evaluate(() => localStorage.getItem('drover.transcripts')), null)
    }))

  it('scrolls a list of 500 transcripts down to the oldest, above its footer', () =>
    walk(
      async (app) => {
        const transcripts = await app.openTranscripts()
        const texts = transcripts.locator('.transcripts__text')
        assert.equal(await texts.count(), 500)
        assert.equal(await texts.first().textContent(), 'kept sentence 500')
        const oldest = texts.last()
        const footer = transcripts.getByRole('button', { name: 'Erase all' })
        assert.equal(await footer.isVisible(), true)
        await oldest.scrollIntoViewIfNeeded()
        const [last, action] = [await oldest.boundingBox(), await footer.boundingBox()]
        assert.ok(last.y >= 0 && last.y + last.height <= action.y, `the oldest should be in view above the footer, found: ${JSON.stringify([last, action])}`)
        assert.ok(action.y + action.height <= PHONE.height, 'the footer should stay on screen')
      },
      { transcripts: 500 }
    ))

  const focused = (page) => page.evaluate(() => document.activeElement?.getAttribute('data-opens') ?? '')
  const panel = (app, name) => app.page.getByRole('tabpanel', { name })
  const family = (app, name) => app.page.getByRole('tab', { name })

  async function back(app) {
    await app.page.waitForTimeout(SETTLE_MS)
    await app.page.goBack()
    await app.page.waitForTimeout(SETTLE_MS)
  }

  async function openReplyServer(app) {
    await app.openSettings()
    await family(app, 'Spoken replies').tap()
    await app.page.locator('[data-opens="replyServer"]').tap()
    await panel(app, 'Reply server').waitFor()
  }

  it('keeps an address typed before the back button of the phone, on the side it was typed', () =>
    walk(
      async (app) => {
        await openReplyServer(app)
        await app.page.locator('#speech-address').fill('https://replies.example.test/v1')
        await back(app)
        const row = app.page.locator('[data-opens="replyServer"]')
        await app.until(() => row.textContent(), (found) => found.includes('replies.example.test'), 'the row should name the new server')
        assert.equal(await focused(app.page), 'replyServer')
        await back(app)
        await family(app, 'Dictation').tap()
        assert.match(await app.page.locator('[data-opens="dictationServer"]').textContent(), /voice\.example\.test/)
      },
      { query: 'lang=en&voice=server&speech=nokey' }
    ))

  it('drops a new server typed before the back button of the phone, so that the saved key stays', () =>
    walk(
      async (app) => {
        await openReplyServer(app)
        await app.page.locator('#speech-address').fill('https://replies.example.test/v1')
        await back(app)
        const row = app.page.locator('[data-opens="replyServer"]')
        assert.match(await row.textContent(), /speech\.example\.test/)
        await row.tap()
        assert.equal(await app.page.locator('#speech-address').inputValue(), 'https://speech.example.test/v1')
        assert.equal(await app.page.locator('#speech-key').getAttribute('placeholder'), 'Saved')
      },
      { query: 'lang=en&speech=server' }
    ))

  const LEFT_BY = {
    'the back button of the phone': back,
    'Escape': (app) => app.page.keyboard.press('Escape'),
    'the arrow on screen': (app) => app.page.locator('button.settings__back').tap()
  }

  for (const [way, leave] of Object.entries(LEFT_BY)) {
    it(`keeps the key when an address still being composed is left with ${way}`, () =>
      walk(
        async (app) => {
          await openReplyServer(app)
          const address = app.page.locator('#speech-address')
          await address.selectText()
          const keyboard = await app.page.context().newCDPSession(app.page)
          await keyboard.send('Input.imeSetComposition', { text: 'https://vo', selectionStart: 10, selectionEnd: 10 })
          assert.equal(await address.inputValue(), 'https://vo')
          await leave(app)
          await app.page.waitForTimeout(SETTLE_MS)
          await app.page.locator('[data-opens="replyServer"]').tap()
          assert.equal(await address.inputValue(), 'https://speech.example.test/v1')
          assert.equal(await app.page.locator('#speech-key').getAttribute('placeholder'), 'Saved')
        },
        { query: 'lang=en&speech=server' }
      ))
  }

  it('erases the key for another server only once confirmed', () =>
    walk(
      async (app) => {
        await openReplyServer(app)
        const address = app.page.locator('#speech-address')
        const key = app.page.locator('#speech-key')
        await address.fill('https://replies.example.test/v1')
        await address.press('Enter')
        await app.page.getByText('Changing the server erases the saved key.').waitFor()
        assert.equal(await key.getAttribute('placeholder'), 'Saved')
        await app.page.locator('[data-move]').tap()
        await app.until(() => key.getAttribute('placeholder'), (found) => found === '', 'the key should be erased')
        assert.equal(await address.inputValue(), 'https://replies.example.test/v1')
        assert.equal(await app.page.locator('[data-move]').count(), 0)
      },
      { query: 'lang=en&speech=server' }
    ))

  it('goes back one page, then to the list, then out of the settings with the back button of the phone', () =>
    walk(
      async (app) => {
        await openReplyServer(app)
        await back(app)
        assert.equal(await panel(app, 'Spoken replies').isVisible(), true)
        assert.equal(await app.page.locator('#speech-address').count(), 0)
        await back(app)
        assert.deepEqual([await family(app, 'Spoken replies').isVisible(), await app.page.locator('#settings-page').isVisible()], [true, false])
        await back(app)
        assert.equal(await app.settings.count(), 0)
      },
      { query: 'lang=en&speech=server' }
    ))

  it('leaves a page with Escape on a computer, then the settings', () =>
    walk(
      async (app) => {
        await app.openSettings()
        await family(app, 'Spoken replies').click()
        await app.page.locator('[data-opens="replyServer"]').click()
        await panel(app, 'Reply server').waitFor()
        await app.page.keyboard.press('Escape')
        await panel(app, 'Spoken replies').waitFor()
        assert.equal(await focused(app.page), 'replyServer')
        await app.page.keyboard.press('Escape')
        await app.until(() => app.settings.count(), (found) => found === 0, 'the settings should close')
      },
      { device: { viewport: DESKTOP }, query: 'lang=en&speech=server' }
    ))

  it('puts the answer keys beside the mic while the agent waits, and sends nothing more', () =>
    walk(
      async (app) => {
        await startListening(app)
        await app.until(app.sent, Boolean, 'the sentence should be sent by itself')
        const keys = app.page.locator('.answer-keys')
        await app.until(() => keys.count(), (found) => found === 1, 'the answer keys should show')
        await app.until(() => app.has('hushed'), Boolean, 'the halo should stop')
        assert.equal(await app.has('awake'), true)
        assert.equal(await app.arrow.count(), 0)
        const before = await app.screen()
        await app.page.waitForTimeout(SETTLE_MS * 4)
        assert.equal(await app.screen(), before, 'nothing more should be written')
      },
      { query: 'lang=en&asks&free=again' }
    ))

  it('dictates into the free-text answer of a question on a computer, without sending', () =>
    walk(
      async (app) => {
        await app.until(() => app.mic.isEnabled(), Boolean, 'the mic should not be greyed on that row')
        await app.page.waitForTimeout(GUARD_MS)
        await app.mic.click()
        await app.labelBecomes('Stop dictating')
        await app.page.waitForTimeout(GUARD_MS)
        await app.mic.click()
        await app.shows(`\u276f 3. ${DICTATED}`, 'the words should reach the answer')
        assert.equal(await app.sent(), false)
      },
      { device: { viewport: DESKTOP }, query: 'lang=en&menu=question&voice=server' }
    ))

  it('offers no mic on that row on a touch screen', () =>
    walk(
      async (app) => {
        const keys = app.page.locator('.answer-keys')
        await app.until(() => keys.count(), (found) => found === 1, 'the answer keys should show')
        await app.page.waitForTimeout(GUARD_MS)
        assert.equal(await app.mic.count(), 0)
      },
      { query: 'lang=en&menu=question' }
    ))

  it('does the same with a mouse and with the shortcut on a computer', () =>
    walk(
      async (app) => {
        const { page, mic } = app
        const held = async (down, up, during) => {
          await page.waitForTimeout(GUARD_MS)
          await down()
          await page.waitForTimeout(HELD_MS)
          await during()
          await up()
        }
        const keys = ['Control', 'Shift', 'KeyD']
        const press = async () => {
          for (const key of keys) {
            await page.keyboard.down(key)
          }
        }
        const release = async () => {
          for (const key of [...keys].reverse()) {
            await page.keyboard.up(key)
          }
        }
        const middle = await app.middleOf(mic)
        await held(
          async () => {
            await page.mouse.move(middle.x, middle.y)
            await page.mouse.down()
          },
          () => page.mouse.up(),
          async () => assert.equal(await app.dialog.isVisible(), true)
        )
        await page.waitForTimeout(GUARD_MS)
        await app.dialog.getByRole('button', { name: 'Start' }).click()
        await app.labelBecomes('Stop free listening')
        await page.waitForTimeout(GUARD_MS)
        await press()
        await release()
        await app.idle()
        await page.waitForTimeout(GUARD_MS)
        await press()
        await release()
        await app.labelBecomes('Stop dictating')
        assert.equal(await app.has('awake'), false)
        await page.waitForTimeout(GUARD_MS)
        await press()
        await release()
        await app.labelBecomes('Dictate')
        await held(press, release, async () => assert.equal(await app.has('awake'), true, 'free listening should start while the keys are down'))
        await app.labelBecomes('Stop free listening')
        await page.waitForTimeout(GUARD_MS)
        await press()
        await release()
        await app.labelBecomes('Dictate')
      },
      { device: { viewport: DESKTOP }, query: 'lang=en&voice=server' }
    ))
})
