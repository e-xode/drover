import { describe, expect, it, vi } from 'vitest'
import { useFullscreen } from '../../src/shared/useFullscreen'

const DESKTOP = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)'
const ANDROID = 'Mozilla/5.0 (Linux; Android 14; wv)'

function press(key) {
  return { key, preventDefault: vi.fn(), stopPropagation: vi.fn() }
}

describe('full screen', () => {
  it('enters and leaves with F11, with no session open', () => {
    const apply = vi.fn()
    const { fullscreen, onKeyDown } = useFullscreen({ apply, userAgent: DESKTOP })
    const event = press('F11')
    onKeyDown(event)
    expect(fullscreen.value).toBe(true)
    expect(event.stopPropagation).toHaveBeenCalled()
    onKeyDown(press('F11'))
    expect(fullscreen.value).toBe(false)
    expect(apply.mock.calls).toEqual([[true], [false]])
  })

  it('leaves Escape to the terminal', () => {
    const apply = vi.fn()
    const { fullscreen, toggle, onKeyDown } = useFullscreen({ apply, userAgent: DESKTOP })
    toggle()
    const event = press('Escape')
    onKeyDown(event)
    expect(fullscreen.value).toBe(true)
    expect(event.preventDefault).not.toHaveBeenCalled()
    expect(event.stopPropagation).not.toHaveBeenCalled()
  })

  it('is not offered on Android', () => {
    const apply = vi.fn()
    const { available, onKeyDown } = useFullscreen({ apply, userAgent: ANDROID })
    const event = press('F11')
    onKeyDown(event)
    expect(available).toBe(false)
    expect(apply).not.toHaveBeenCalled()
    expect(event.preventDefault).not.toHaveBeenCalled()
  })
})
