import { describe, expect, it, vi } from 'vitest'
import { useFullscreen } from '../../src/shared/useFullscreen'

const DESKTOP = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64)'
const ANDROID = 'Mozilla/5.0 (Linux; Android 14; wv)'

function press(key) {
  return { key, preventDefault: vi.fn(), stopPropagation: vi.fn() }
}

describe('full screen', () => {
  it('enters and leaves with F11, with no session open', async () => {
    const apply = vi.fn()
    const { fullscreen, onKeyDown } = useFullscreen({ apply, userAgent: DESKTOP })
    const event = press('F11')
    await onKeyDown(event)
    expect(fullscreen.value).toBe(true)
    expect(event.stopPropagation).toHaveBeenCalled()
    await onKeyDown(press('F11'))
    expect(fullscreen.value).toBe(false)
    expect(apply.mock.calls).toEqual([[true], [false]])
  })

  it('leaves Escape to the terminal', async () => {
    const apply = vi.fn()
    const { fullscreen, toggle, onKeyDown } = useFullscreen({ apply, userAgent: DESKTOP })
    await toggle()
    const event = press('Escape')
    onKeyDown(event)
    expect(fullscreen.value).toBe(true)
    expect(event.preventDefault).not.toHaveBeenCalled()
    expect(event.stopPropagation).not.toHaveBeenCalled()
  })

  it('keeps its state when the window refuses', async () => {
    const failure = new Error('refused')
    const report = vi.spyOn(console, 'error').mockImplementation(() => {})
    const apply = vi.fn().mockRejectedValue(failure)
    const { fullscreen, toggle } = useFullscreen({ apply, userAgent: DESKTOP })
    await toggle()
    expect(fullscreen.value).toBe(false)
    expect(report).toHaveBeenCalledWith(failure)
    report.mockRestore()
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

  it('is not offered where the window is left as it is, as in the demonstration', () => {
    const apply = vi.fn()
    const { available, onKeyDown } = useFullscreen({ apply, userAgent: DESKTOP, enabled: false })
    const event = press('F11')
    onKeyDown(event)
    expect(available).toBe(false)
    expect(apply).not.toHaveBeenCalled()
    expect(event.preventDefault).not.toHaveBeenCalled()
  })
})
