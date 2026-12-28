import { describe, expect, it } from 'vitest'
import { warnsOfWindows } from '../../src/shared/windows'

describe('warning before a Windows machine is added', () => {
  it('warns once when this build carries no engine for Windows', () => {
    expect(warnsOfWindows({ windows: true, windowsEngine: false }, false)).toBe(true)
    expect(warnsOfWindows({ windows: true }, false)).toBe(true)
    expect(warnsOfWindows({ windows: true, windowsEngine: false }, true)).toBe(false)
  })

  it('says nothing when this build carries the engine for Windows', () => {
    expect(warnsOfWindows({ windows: true, windowsEngine: true }, false)).toBe(false)
  })

  it('says nothing for a machine that is not Windows', () => {
    expect(warnsOfWindows({ windows: false, windowsEngine: false }, false)).toBe(false)
    expect(warnsOfWindows({ windows: false, windowsEngine: true }, false)).toBe(false)
  })
})
