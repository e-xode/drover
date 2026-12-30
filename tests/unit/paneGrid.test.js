import { describe, expect, it } from 'vitest'
import { createPaneGrid } from '../../src/panes/paneGrid'

function setup({ fitted = { cols: 121, rows: 49 }, frame = { cols: 0, rows: 0 }, held } = {}) {
  const terminal = {
    cols: 80,
    rows: 24,
    resize(cols, rows) {
      terminal.cols = cols
      terminal.rows = rows
    }
  }
  const fit = { size: fitted, fit: () => terminal.resize(fit.size.cols, fit.size.rows) }
  const orders = []
  const send = async (cols, rows) => {
    orders.push(`${cols}x${rows}`)
  }
  const grid = createPaneGrid({
    terminal,
    fit,
    frame,
    held,
    remember(cols, rows) {
      frame.cols = cols
      frame.rows = rows
    }
  })
  return { terminal, fit, frame, orders, send, grid }
}

describe('pane grid', () => {
  it('gives a hidden pane the grid of the visible one before it attaches', () => {
    const frame = { cols: 0, rows: 0 }
    const visible = setup({ frame })
    const hidden = setup({ frame })
    expect(hidden.grid.followFrame()).toBe(false)
    expect(hidden.grid.current()).toEqual({ cols: 80, rows: 24 })
    visible.grid.fitVisible()
    expect(hidden.grid.followFrame()).toBe(true)
    expect(hidden.grid.current()).toEqual({ cols: 121, rows: 49 })
  })

  it('sends a size only when it differs from the last one the machine was given', () => {
    const { grid, fit, orders, send } = setup()
    grid.fitVisible()
    grid.attached(grid.current(), send)
    grid.fitVisible()
    grid.fitVisible()
    expect(orders).toEqual([])
    fit.size = { cols: 118, rows: 49 }
    grid.fitVisible()
    grid.fitVisible()
    expect(orders).toEqual(['118x49'])
  })

  it('tells the machine when the grid changed while the terminal was being opened', () => {
    const { grid, fit, orders, send } = setup()
    grid.fitVisible()
    const asked = grid.current()
    fit.size = { cols: 100, rows: 40 }
    grid.fitVisible()
    grid.attached(asked, send)
    grid.fitVisible()
    expect(orders).toEqual(['100x40'])
  })

  it('sends nothing for a hidden pane, and keeps the size the machine was given', () => {
    const frame = { cols: 121, rows: 49 }
    const { grid, orders, send } = setup({ frame })
    grid.followFrame()
    grid.attached(grid.current(), send)
    frame.cols = 110
    expect(grid.followFrame()).toBe(true)
    expect(orders).toEqual([])
    expect(grid.current()).toEqual({ cols: 121, rows: 49 })
    grid.detached()
    frame.cols = 90
    grid.followFrame()
    expect(orders).toEqual([])
    expect(grid.current()).toEqual({ cols: 121, rows: 49 })
  })

  it('refits a pane and tells the machine once it is shown again', () => {
    const frame = { cols: 121, rows: 49 }
    const { grid, fit, orders, send } = setup({ frame })
    grid.followFrame()
    grid.attached(grid.current(), send)
    frame.cols = 110
    grid.followFrame()
    fit.size = { cols: 110, rows: 49 }
    grid.fitVisible()
    grid.fitVisible()
    expect(orders).toEqual(['110x49'])
  })

  it('sends its size again each time a pane comes back on screen, even unchanged', () => {
    const { grid, orders, send } = setup()
    grid.fitShown()
    expect(orders).toEqual([])
    grid.attached(grid.current(), send)
    grid.fitVisible()
    expect(orders).toEqual([])
    grid.fitShown()
    grid.fitVisible()
    grid.fitShown()
    expect(orders).toEqual(['121x49', '121x49'])
  })

  it('sends nothing for a pane that comes back while its terminal is closed', () => {
    const { grid, orders, send } = setup()
    grid.attached(grid.current(), send)
    grid.detached()
    grid.fitShown()
    expect(orders).toEqual([])
  })

  it('sends nothing while the column is dragged, then one size once it is let go', () => {
    const drag = { on: false }
    const { grid, fit, terminal, orders, send } = setup({ held: () => drag.on })
    grid.fitVisible()
    grid.attached(grid.current(), send)
    drag.on = true
    for (const cols of [116, 110, 104]) {
      fit.size = { cols, rows: 49 }
      grid.fitVisible()
      grid.fitShown()
    }
    expect(orders).toEqual([])
    expect(terminal.cols).toBe(121)
    drag.on = false
    grid.fitVisible()
    grid.fitVisible()
    expect(orders).toEqual(['104x49'])
  })

  it('sends nothing after a drag that ends on the same grid', () => {
    const drag = { on: true }
    const { grid, orders, send } = setup({ held: () => drag.on })
    grid.attached({ cols: 121, rows: 49 }, send)
    grid.fitVisible()
    drag.on = false
    grid.fitVisible()
    expect(orders).toEqual([])
  })
})
