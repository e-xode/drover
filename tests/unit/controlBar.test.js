import { createSSRApp, effectScope, nextTick, reactive, ref } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import BaseDialog from '../../src/components/BaseDialog.vue'
import ControlBar from '../../src/components/ControlBar.vue'
import { i18n } from '../../src/i18n'
import { paneCovered, useCover } from '../../src/shared/overlays'
import { HOLD_MS } from '../../src/shared/press'
import { offersSend } from '../../src/shared/promptControl'
import { SWAP_GUARD_MS } from '../../src/shared/tapGuard'
import { useAgentControls } from '../../src/shared/useAgentControls'
import { useBarPresses } from '../../src/shared/useBarPresses'

const FLAGS = [false, true]

const rendered = (component, props) => renderToString(createSSRApp(component, props).use(i18n))
const bar = (props) => rendered(ControlBar, { dictates: true, ...props })

async function slotsOf(props) {
  const html = await bar(props)
  const voice = html.slice(html.indexOf('control-bar__voice'))
  return [...voice.matchAll(/<(button|span class="control-bar__empty")[^>]*>/g)].map(([tag]) => /aria-label="([^"]+)"/.exec(tag)?.[1] ?? 'empty')
}

describe('the bar under the terminal', () => {
  it('has the keys button on every tab, with or without a speech service', async () => {
    for (const dictates of FLAGS) {
      const html = await bar({ dictates })
      expect(html).toContain('aria-label="Keys"')
      expect(html.includes('aria-label="Dictate"')).toBe(dictates)
    }
  })

  it('draws the square that stops while recording, whatever else holds the mic', async () => {
    const html = await bar({ listening: true, recording: true, frozen: true })
    expect(html).toContain('aria-label="Stop dictating"')
    expect(html).not.toContain('disabled')
  })

  it('runs a line along its top edge while the words are on their way, and at no other time', async () => {
    expect(await bar({ transcribing: true })).toContain('control-bar__glide')
    for (const still of [{}, { listening: true, recording: true }, { sendable: true }]) {
      expect(await bar(still)).not.toContain('control-bar__glide')
    }
  })

  it('lets the arrow and its empty place be touched from above, unless the keys or a message with its button are there', async () => {
    for (const shown of [{ paired: true, sendable: true }, { paired: true }]) {
      expect(await bar(shown)).toContain('control-bar--reach')
    }
    for (const taken of [{ keysOpen: true }, { desk: true }, { noticed: true }]) {
      expect(await bar({ paired: true, sendable: true, ...taken })).not.toContain('control-bar--reach')
    }
  })

  it('holds the mic and the arrow still while the agent asks or the tab is not there', async () => {
    const html = await bar({ frozen: true, sendable: true })
    expect(html).toMatch(/disabled[^>]*aria-label="Dictate"/)
    expect(html).toMatch(/disabled[^>]*aria-label="Send"/)
    expect(html).not.toMatch(/disabled[^>]*aria-label="Keys"/)
  })

  it('keeps the arrow, inactive, while the prompt is out of view', async () => {
    expect(await bar({ sendable: true, unplaced: true })).toMatch(/disabled[^>]*aria-label="Send"/)
    expect(await bar({ sendable: true })).not.toMatch(/disabled[^>]*aria-label="Send"/)
  })

  it('takes the answers to a question in the place of the mic', async () => {
    const html = await bar({ answering: true })
    expect(html).toContain('answer-keys')
    expect(html).not.toContain('control-bar__voice')
    expect(html).toContain('aria-label="Keys"')
    expect(await bar({ dictates: false, answering: true })).toContain('answer-keys')
  })

  it('marks the keys button for a question whose answers are not shown', async () => {
    expect(await bar({ marked: true })).toContain('control-bar__pip')
    expect(await bar({})).not.toContain('control-bar__pip')
  })
})

describe('the two places of an agent tab', () => {
  it('has the mic at the edge while idle or starting', async () => {
    expect(await slotsOf({})).toEqual(['Dictate'])
    expect(await slotsOf({ listening: true })).toEqual(['Dictate'])
  })

  it('keeps the edge empty while dictating and while the words are on their way', async () => {
    expect(await slotsOf({ paired: true, listening: true, recording: true })).toEqual(['Stop dictating', 'empty'])
    expect(await slotsOf({ paired: true, listening: true })).toEqual(['Dictate', 'empty'])
    expect(await slotsOf({ paired: true })).toEqual(['Dictate', 'empty'])
  })

  it('puts the arrow at the edge once there is something to send, and not while listening', async () => {
    expect(await slotsOf({ sendable: true, paired: true })).toEqual(['Dictate', 'Send'])
    expect(await slotsOf({ sendable: true, paired: true, listening: true })).toEqual(['Dictate', 'empty'])
    expect(await slotsOf({ sendable: true, paired: true, listening: true, recording: true })).toEqual(['Stop dictating', 'empty'])
  })

  it('never puts the square where the arrow goes', async () => {
    for (const listening of FLAGS) {
      for (const recording of FLAGS) {
        for (const sendable of FLAGS) {
          const slots = await slotsOf({ paired: true, listening, recording, sendable })
          expect(slots).toHaveLength(2)
          expect(slots[1]).not.toBe('Stop dictating')
          expect(slots[0]).not.toBe('Send')
        }
      }
    }
  })

  it('cannot send twice, and greys the mic only when it cannot be used', async () => {
    const html = await bar({ sendable: true, sending: true })
    expect(html).toMatch(/disabled[^>]*aria-label="Send"/)
    expect(html).not.toMatch(/disabled[^>]*aria-label="Dictate"/)
    expect(html).toContain('control-bar__mic--quiet')
  })

  it('is offered by the agents Drover starts only', () => {
    expect(['claude', 'opencode', 'bash', 'codex'].map(offersSend)).toEqual([true, true, false, false])
  })
})

describe('the answers to an agent while a dictation records', () => {
  afterEach(() => vi.restoreAllMocks())

  it('wait for the square to be gone, then come', async () => {
    vi.spyOn(console, 'warn').mockImplementation(() => {})
    const state = ref(null)
    const busy = ref(true)
    const scope = effectScope()
    const controls = scope.run(() => useAgentControls({ tabId: () => 'tab', state: () => state.value, send: () => {}, busy: () => busy.value }))
    state.value = 'waiting'
    await nextTick()
    expect([controls.answering.value, controls.marked.value]).toEqual([false, true])
    busy.value = false
    await nextTick()
    expect([controls.answering.value, controls.marked.value]).toEqual([true, false])
    scope.stop()
  })
})

describe('what covers the session pane', () => {
  it('is counted until the last cover is gone', () => {
    const menu = ref(false)
    const app = effectScope()
    const dialog = effectScope()
    app.run(() => useCover(() => menu.value))
    expect(paneCovered.value).toBe(false)
    dialog.run(() => useCover())
    expect(paneCovered.value).toBe(true)
    dialog.stop()
    expect(paneCovered.value).toBe(false)
    app.stop()
  })

  it('includes every dialog', async () => {
    expect(paneCovered.value).toBe(false)
    await rendered(BaseDialog, { title: 'Example' })
    expect(paneCovered.value).toBe(true)
  })
})

describe('the mic while free listening is on', () => {
  it('turns it off, and stays usable on a tab that cannot take words', async () => {
    const html = await bar({ awake: true, frozen: true })
    expect(html).toContain('control-bar__mic--awake')
    expect(html).toContain('aria-label="Stop free listening"')
    expect(html).not.toMatch(/control-bar__mic[^>]*disabled/)
    expect(html).not.toContain('control-bar__mic--hushed')
  })

  it('stops its halo while the microphone is closed', async () => {
    expect(await bar({ awake: true, hushed: true })).toContain('control-bar__mic--hushed')
  })

  it('stays beside the answer keys, alone', async () => {
    const html = await bar({ awake: true, hushed: true, answering: true, sendable: true, paired: true })
    expect(html).toContain('answer-keys')
    expect(html).toContain('control-bar__mic--awake')
    expect(html).not.toContain('control-bar__send')
    expect(html).not.toContain('control-bar__empty')
  })

  it('leaves the answer keys alone when it is off', async () => {
    expect(await bar({ answering: true })).not.toContain('control-bar__mic')
  })

  it('still stops a dictation first', async () => {
    const html = await bar({ awake: true, recording: true })
    expect(html).not.toContain('control-bar__mic--awake')
    expect(html).toContain('control-bar__mic--recording')
  })
})

describe('the input line on a computer', () => {
  it('has the mic and the arrow, without the keys button of a phone', async () => {
    const html = await bar({ desk: true, sendable: true, marked: true })
    expect(html).toContain('control-bar--desk')
    expect(html).not.toContain('control-bar__keys')
    expect(html).not.toContain('control-bar__pip')
    expect(await slotsOf({ desk: true, sendable: true, paired: true })).toEqual(['Dictate', 'Send'])
  })

  it('says that the service writes the words, and lets the dictation be discarded', async () => {
    const html = await bar({ desk: true, listening: true, transcribing: true, paired: true })
    expect(html).toContain('Transcribing')
    expect(html).toContain('aria-label="Discard the dictation"')
    expect(html).toContain('control-bar__mic--transcribing')
    expect(html).not.toMatch(/control-bar__mic[^>]*disabled/)
    expect(await bar({})).not.toContain('control-bar__word')
  })
})

describe('the shortcut of the mic', () => {
  it('starts at once after what is in the bar changed, where a click waits', () => {
    const acted = []
    const scope = effectScope()
    const presses = scope.run(() =>
      useBarPresses({ live: () => ({ place: true }), dictate: () => acted.push('dictate'), stop: () => {}, send: () => {}, sleep: () => {}, hold: () => {}, abandon: () => {} })
    )
    presses.mic.click({ detail: 0 })
    expect(acted).toEqual([])
    presses.key()
    expect(acted).toEqual(['dictate'])
    scope.stop()
  })
})

describe('the mic held for two seconds', () => {
  beforeEach(() => vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] }))
  afterEach(() => vi.useRealTimers())

  function held(live) {
    const acted = []
    const scope = effectScope()
    const presses = scope.run(() =>
      useBarPresses({
        live: () => ({ place: true, ...live }),
        dictate: () => acted.push('dictate'),
        stop: () => acted.push('stop'),
        send: () => {},
        sleep: () => acted.push('sleep'),
        hold: () => acted.push('hold'),
        abandon: () => acted.push('abandon')
      })
    )
    const target = { disabled: false, getBoundingClientRect: () => ({ left: 0, right: 48, top: 0, bottom: 48 }) }
    const fire = (type) => presses.mic[type]({ currentTarget: target, changedTouches: [{ identifier: 1, clientX: 24, clientY: 24 }], preventDefault: () => {} })
    return { acted, presses, fire, scope }
  }

  it('opens free listening under the finger, and the release starts nothing', () => {
    const { acted, fire, scope } = held({ holds: true })
    fire('touchstart')
    vi.advanceTimersByTime(HOLD_MS)
    expect(acted).toEqual(['hold'])
    fire('touchend')
    expect(acted).toEqual(['hold'])
    scope.stop()
  })

  it('stays a tap where there is nothing to hold: no free listening, recording, awake or transcribing', () => {
    const cases = [
      [{}, 'dictate'],
      [{ holds: true, recording: true }, 'stop'],
      [{ holds: true, awake: true }, 'sleep'],
      [{ holds: true, transcribing: true }, 'abandon']
    ]
    for (const [live, expected] of cases) {
      const { acted, presses, fire, scope } = held(live)
      expect(presses.holdable()).toBe(false)
      vi.advanceTimersByTime(HOLD_MS)
      fire('touchstart')
      vi.advanceTimersByTime(HOLD_MS)
      expect(acted).toEqual([])
      fire('touchend')
      expect(acted).toEqual([expected])
      scope.stop()
    }
  })
})

describe('the mic while a reply is read', () => {
  beforeEach(() => vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] }))
  afterEach(() => vi.useRealTimers())

  it('shows the speaker on the filled disc, without its halo', async () => {
    const html = await bar({ awake: true, speaking: true, hushed: true })
    expect(html).toContain('aria-label="Stop the voice"')
    expect(html).toContain('app-icon--speaker')
    expect(html).toContain('control-bar__mic--awake')
    expect(html).toContain('control-bar__mic--hushed')
  })

  function speakingBar() {
    const acted = []
    const live = reactive({ place: true, awake: true, speaking: true })
    const scope = effectScope()
    const presses = scope.run(() =>
      useBarPresses({
        live: () => ({ ...live }),
        dictate: () => {},
        stop: () => {},
        send: () => {},
        sleep: () => acted.push('sleep'),
        hold: () => {},
        abandon: () => {},
        hush: () => acted.push('hush')
      })
    )
    return { acted, live, presses, scope }
  }

  it('stops the voice with a first tap and ends the listening with a second one', () => {
    const { acted, live, presses, scope } = speakingBar()
    presses.key()
    live.speaking = false
    presses.shown.value
    presses.key()
    expect(acted).toEqual(['hush', 'sleep'])
    scope.stop()
  })

  it('ignores for a moment a tap meant for a voice that just ended by itself', () => {
    const { acted, live, presses, scope } = speakingBar()
    presses.shown.value
    live.speaking = false
    presses.shown.value
    presses.key()
    expect(acted).toEqual([])
    vi.advanceTimersByTime(SWAP_GUARD_MS)
    presses.key()
    expect(acted).toEqual(['sleep'])
    scope.stop()
  })
})
