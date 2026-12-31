import { describe, expect, it } from 'vitest'
import { barPlace } from '../../src/panes/barPlace'

const SIZES = { bar: 54, handle: 22 }
const pane = (top, bottom, center = 200) => ({ top, bottom, center, width: 400, height: 700 })

describe('the place of the selection bar', () => {
  it('is above the selection where there is room', () => {
    expect(barPlace(pane(300, 315), SIZES)).toEqual({ y: 238, along: 0.5 })
    expect(barPlace(pane(62, 77), SIZES).y).toBe(0)
  })

  it('goes below the handles near the top edge', () => {
    expect(barPlace(pane(61, 76), SIZES).y).toBe(106)
    expect(barPlace(pane(8, 23), { bar: 54, handle: 0 }).y).toBe(31)
  })

  it('stays at the top where neither side holds it', () => {
    expect(barPlace(pane(8, 680), SIZES).y).toBe(0)
  })

  it('leans with the selection and never past a side of the pane', () => {
    expect(barPlace(pane(300, 315, 100), SIZES).along).toBe(0.25)
    expect(barPlace(pane(300, 315, -20), SIZES).along).toBe(0)
    expect(barPlace(pane(300, 315, 460), SIZES).along).toBe(1)
    expect(barPlace({ top: 300, bottom: 315, center: 0, width: 0, height: 700 }, SIZES).along).toBe(0.5)
  })
})
