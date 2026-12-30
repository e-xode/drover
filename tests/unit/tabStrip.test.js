import { createSSRApp, effectScope, ref } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import TabList from '../../src/components/TabList.vue'
import { i18n } from '../../src/i18n'
import { SWAP_GUARD_MS } from '../../src/shared/tapGuard'
import { edgesOf, hiddenWaits } from '../../src/shared/tabView'
import { useTabStrip } from '../../src/shared/useTabStrip'

const IDS = ['one', 'two', 'three']
const shares = (values) => (id) => values[IDS.indexOf(id)]

describe('the tabs the strip does not show', () => {
  it('fades the side where the first or the last tab is cut', () => {
    expect(edgesOf(IDS, shares([1, 1, 1]))).toEqual({ left: false, right: false })
    expect(edgesOf(IDS, shares([1, 1, 0.6]))).toEqual({ left: false, right: true })
    expect(edgesOf(IDS, shares([0, 1, 1]))).toEqual({ left: true, right: false })
    expect(edgesOf([], shares([]))).toEqual({ left: false, right: false })
  })

  it('counts a waiting one only when it is mostly out of view', () => {
    const waits = (id) => id === 'three'
    expect(hiddenWaits(IDS, shares([1, 1, 0]), waits)).toBe(true)
    expect(hiddenWaits(IDS, shares([1, 1, 0.8]), waits)).toBe(false)
    expect(hiddenWaits(IDS, shares([0, 1, 1]), waits)).toBe(false)
  })
})

describe('the cross of the open tab on a touch screen', () => {
  let now = 0

  beforeEach(() => {
    now = 10000
    vi.spyOn(performance, 'now').mockImplementation(() => now)
    vi.spyOn(console, 'warn').mockImplementation(() => {})
  })
  afterEach(() => vi.restoreAllMocks())

  function strip(touch) {
    const active = ref('one')
    const scope = effectScope()
    const view = scope.run(() => useTabStrip({ strip: ref(null), ids: () => IDS, active: () => active.value, visible: () => true, waits: () => false, touch }))
    return { active, view, scope }
  }

  it('ignores the second tap of a double tap that opened the tab', () => {
    const { active, view, scope } = strip(true)
    expect(view.closes()).toBe(true)
    active.value = 'two'
    now += 100
    expect(view.closes()).toBe(false)
    now += SWAP_GUARD_MS
    expect(view.closes()).toBe(true)
    scope.stop()
  })

  it('closes at once with a mouse, as before', () => {
    const { active, view, scope } = strip(false)
    active.value = 'two'
    expect(view.closes()).toBe(true)
    scope.stop()
  })
})

describe('the list of tabs', () => {
  const rows = [
    { id: 'one', label: 'Claude 1', active: true, state: 'waiting', stateLabelKey: 'states.waiting', finished: [] },
    { id: 'two', label: 'Bash 2', active: false, state: null, stateLabelKey: '', finished: [] }
  ]
  const list = (props) => renderToString(createSSRApp(TabList, { rows, ...props }).use(i18n))

  it('says the name and the state of each tab, and offers a new one', async () => {
    const html = await list()
    expect(html).toContain('Claude 1')
    expect(html).toContain('Bash 2')
    expect(html).toContain('Waiting for you')
    expect(html).toContain('New tab')
    expect(html.match(/aria-label="Stop this tab"/g)).toHaveLength(2)
    expect(html.match(/aria-current="true"/g)).toHaveLength(1)
  })

  it('closes nothing while a tab is being closed', async () => {
    expect(await list({ closable: false })).toMatch(/disabled[^>]*aria-label="Stop this tab"/)
    expect(await list()).not.toContain('disabled')
  })
})
