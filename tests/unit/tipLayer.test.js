import { readdirSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { parse } from 'vue/compiler-sfc'
import { placeTip, TIP_DELAY_MS, watchTips } from '../../src/shared/tips'

const ELEMENT_NODE = 1
const ATTRIBUTE = 6
const DIRECTIVE = 7
const COMPONENTS_WITH_A_TITLE = ['BaseDialog', 'GateCard', 'SettingGroup']

const box = (left, top, width, height) => ({ left, top, width, height, right: left + width, bottom: top + height })
const WINDOW = box(8, 8, 784, 584)
const SIZE = { width: 100, height: 30 }

function node({ text = null, rect = box(400, 300, 32, 32), parent = null } = {}) {
  const element = {
    parentNode: parent,
    isConnected: true,
    hidden: false,
    focusVisible: true,
    getAttribute: () => text,
    retext: (next) => (text = next),
    getClientRects: () => (element.hidden ? [] : [rect]),
    getBoundingClientRect: () => rect,
    closest: () => (text === null ? parent?.closest() ?? null : element),
    contains: (other) => Boolean(other) && (other === element || element.contains(other.parentNode)),
    matches: () => element.focusVisible
  }
  return element
}

function target(extra = {}) {
  const heard = new Map()
  return {
    ...extra,
    addEventListener: (type, act) => heard.set(type, act),
    removeEventListener: (type) => heard.delete(type),
    send: (type, event = {}) => heard.get(type)?.(event),
    listening: () => heard.size
  }
}

function layer() {
  const observers = []
  const page = target()
  const view = target({
    MutationObserver: class {
      constructor(changed) {
        observers.push(changed)
      }
      observe() {}
      disconnect() {}
    }
  })
  const classes = new Set()
  const tip = {
    style: {},
    classList: { add: (name) => classes.add(name), remove: (name) => classes.delete(name) },
    getBoundingClientRect: () => SIZE
  }
  const bubble = { textContent: '' }
  const stop = watchTips({ page, view, frame: { getBoundingClientRect: () => WINDOW }, tip, bubble })
  const shown = () => (classes.has('tip--shown') ? bubble.textContent : null)
  const hover = (element, pointerType = 'mouse') => page.send('pointerover', { target: element, pointerType })
  const unhover = (element, to = null) => page.send('pointerout', { target: element, relatedTarget: to })
  const focus = (element) => page.send('focusin', { target: element })
  const change = () => observers[0]()
  return { page, view, tip, stop, shown, hover, unhover, focus, change }
}

const wait = () => vi.advanceTimersByTime(TIP_DELAY_MS)

beforeEach(() => vi.useFakeTimers())
afterEach(() => vi.useRealTimers())

describe('the place of a tooltip', () => {
  it('is above the control and centred on it', () => {
    expect(placeTip(box(400, 300, 32, 32), SIZE, WINDOW)).toEqual({ top: 270, left: 366 })
  })

  it('is below when there is no room above', () => {
    expect(placeTip(box(400, 10, 32, 32), SIZE, WINDOW).top).toBe(42)
  })

  it('never leaves the window', () => {
    expect(placeTip(box(0, 300, 32, 32), SIZE, WINDOW).left).toBe(8)
    expect(placeTip(box(780, 300, 20, 20), SIZE, WINDOW).left).toBe(692)
    expect(placeTip(box(400, 10, 32, 580), SIZE, WINDOW).top).toBe(8)
  })
})

describe('the tooltip layer', () => {
  it('shows the text of a hovered control after the delay', () => {
    const { tip, shown, hover } = layer()
    hover(node({ text: 'Rename' }))
    vi.advanceTimersByTime(TIP_DELAY_MS - 1)
    expect(shown()).toBeNull()
    vi.advanceTimersByTime(1)
    expect(shown()).toBe('Rename')
    expect(tip.style).toEqual({ left: '358px', top: '262px' })
    expect(TIP_DELAY_MS).toBe(400)
  })

  it('takes the nearest control, from inside it as well', () => {
    const { shown, hover, unhover } = layer()
    const outer = node({ text: 'Machine' })
    const drawing = node({ parent: outer })
    const inner = node({ text: '3 sessions', parent: outer })
    hover(drawing)
    wait()
    expect(shown()).toBe('Machine')
    unhover(drawing, inner)
    hover(inner)
    wait()
    expect(shown()).toBe('3 sessions')
    unhover(inner, outer)
    hover(outer)
    wait()
    expect(shown()).toBe('Machine')
  })

  it('shows nothing when the pointer leaves before the delay', () => {
    const { shown, hover, unhover } = layer()
    const control = node({ text: 'Hide' })
    hover(control)
    unhover(control)
    wait()
    expect(shown()).toBeNull()
  })

  it('shows nothing on touch, and nothing on a focus that shows no ring', () => {
    const { page, view, shown, hover, focus } = layer()
    const control = node({ text: 'Hide' })
    hover(control, 'touch')
    page.send('pointerdown', { pointerType: 'touch' })
    focus(control)
    wait()
    expect(shown()).toBeNull()
    view.send('keydown')
    control.focusVisible = false
    focus(control)
    wait()
    expect(shown()).toBeNull()
  })

  it('shows on keyboard focus until the focus leaves, whatever the pointer does', () => {
    const { page, shown, focus, hover, unhover } = layer()
    const control = node({ text: 'Settings' })
    focus(control)
    wait()
    hover(control)
    unhover(control)
    hover(node())
    expect(shown()).toBe('Settings')
    page.send('focusout', { target: control })
    expect(shown()).toBeNull()
  })

  it('hides at once on a press, a key, a scroll around the control and a window blur', () => {
    const { page, view, shown, hover, unhover } = layer()
    const list = node()
    const control = node({ text: 'Hide', parent: list })
    const endings = [
      () => page.send('pointerdown', { pointerType: 'mouse' }),
      () => view.send('keydown', { key: 'Escape' }),
      () => page.send('scroll', { target: list }),
      () => view.send('blur')
    ]
    for (const ending of endings) {
      hover(control)
      wait()
      expect(shown()).toBe('Hide')
      ending()
      expect(shown()).toBeNull()
      hover(control)
      wait()
      expect(shown()).toBeNull()
      unhover(control)
    }
  })

  it('stays while something else scrolls, such as the terminal', () => {
    const { page, shown, hover } = layer()
    hover(node({ text: 'Hide' }))
    wait()
    page.send('scroll', { target: node() })
    expect(shown()).toBe('Hide')
  })

  it('follows the text of its control and goes with it', () => {
    const { shown, hover, change } = layer()
    const control = node({ text: 'Full screen' })
    hover(control)
    wait()
    control.retext('Leave full screen')
    change()
    expect(shown()).toBe('Leave full screen')
    control.isConnected = false
    change()
    expect(shown()).toBeNull()
  })

  it('shows nothing for a control gone or hidden before the delay', () => {
    const { shown, hover } = layer()
    const gone = node({ text: 'Close' })
    hover(gone)
    gone.isConnected = false
    wait()
    const hidden = node({ text: 'Close' })
    hover(hidden)
    hidden.hidden = true
    wait()
    expect(shown()).toBeNull()
    expect(vi.getTimerCount()).toBe(0)
  })

  it('leaves no listener and no timer behind', () => {
    const { page, view, stop, shown, hover } = layer()
    hover(node({ text: 'Close' }))
    stop()
    expect(page.listening() + view.listening()).toBe(0)
    expect(vi.getTimerCount()).toBe(0)
    expect(shown()).toBeNull()
  })
})

const sources = fileURLToPath(new URL('../../src', import.meta.url))

function nativeTitles(element, found = []) {
  if (element.type === ELEMENT_NODE && !COMPONENTS_WITH_A_TITLE.includes(element.tag)) {
    const titled = element.props.some(
      (prop) => (prop.type === ATTRIBUTE && prop.name === 'title') || (prop.type === DIRECTIVE && prop.name === 'bind' && prop.arg?.content === 'title')
    )
    if (titled) {
      found.push(`<${element.tag}> line ${element.loc.start.line}`)
    }
  }
  for (const child of element.children ?? []) {
    nativeTitles(child, found)
  }
  return found
}

describe('the controls of the interface', () => {
  it('never use the tooltip of the system', () => {
    const found = readdirSync(sources, { recursive: true })
      .filter((file) => file.endsWith('.vue'))
      .flatMap((file) => {
        const { descriptor } = parse(readFileSync(join(sources, file), 'utf8'))
        return nativeTitles(descriptor.template.ast).map((place) => `${file} ${place}`)
      })
    expect(found).toEqual([])
  })
})
