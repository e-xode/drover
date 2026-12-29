import { describe, expect, it } from 'vitest'
import { clampOffset, edgeSpeed, movedTo, shiftOf, slotStart, targetIndex } from '../../src/shared/dragGeometry'

const boxes = [
  { start: 0, size: 100 },
  { start: 100, size: 60 },
  { start: 160, size: 140 }
]

describe('where a lifted tab lands', () => {
  it('stays within its list', () => {
    expect(clampOffset(boxes, 0, -50)).toBe(0)
    expect(clampOffset(boxes, 0, 900)).toBe(200)
    expect(clampOffset(boxes, 2, -900)).toBe(-160)
  })

  it('changes place when its leading edge passes the middle of a neighbour', () => {
    expect(targetIndex(boxes, 0, 30)).toBe(0)
    expect(targetIndex(boxes, 0, 31)).toBe(1)
    expect(targetIndex(boxes, 0, 131)).toBe(2)
    expect(targetIndex(boxes, 2, -30)).toBe(2)
    expect(targetIndex(boxes, 2, -31)).toBe(1)
    expect(targetIndex(boxes, 2, -111)).toBe(0)
    expect(targetIndex(boxes, 1, 0)).toBe(1)
  })

  it('counts the space between items in the place it opens', () => {
    const spaced = [
      { start: 8, size: 30 },
      { start: 50, size: 200 },
      { start: 262, size: 90 }
    ]
    expect([0, 1, 2].map((index) => shiftOf(spaced, 0, 2, index))).toEqual([0, -42, -42])
    expect(slotStart(spaced, 0, 2)).toBe(322)
    expect(slotStart(spaced, 2, 0)).toBe(8)
  })

  it('opens a place of its own size', () => {
    expect([0, 1, 2].map((index) => shiftOf(boxes, 0, 2, index))).toEqual([0, -100, -100])
    expect([0, 1, 2].map((index) => shiftOf(boxes, 2, 0, index))).toEqual([140, 140, 0])
    expect([0, 1, 2].map((index) => shiftOf(boxes, 1, 1, index))).toEqual([0, 0, 0])
    expect(slotStart(boxes, 0, 2)).toBe(200)
    expect(slotStart(boxes, 2, 0)).toBe(0)
    expect(slotStart(boxes, 1, 1)).toBe(100)
  })

  it('gives the new order', () => {
    expect(movedTo(['a', 'b', 'c'], 0, 2)).toEqual(['b', 'c', 'a'])
    expect(movedTo(['a', 'b', 'c'], 2, 0)).toEqual(['c', 'a', 'b'])
    expect(movedTo(['a', 'b', 'c'], 1, 1)).toEqual(['a', 'b', 'c'])
  })

  it('scrolls faster nearer an edge and not away from them', () => {
    expect(edgeSpeed(200, 0, 400, 44, 720)).toBe(0)
    expect(edgeSpeed(0, 0, 400, 44, 720)).toBe(-720)
    expect(edgeSpeed(-30, 0, 400, 44, 720)).toBe(-720)
    expect(edgeSpeed(378, 0, 400, 44, 720)).toBe(360)
  })
})
