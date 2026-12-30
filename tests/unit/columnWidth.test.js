import { compileString } from 'sass-embedded'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { createColumnResize } from '../../src/shared/columnResize'
import { clampWidth, clearColumnWidth, COLUMN_DEFAULT, COLUMN_MAX, COLUMN_MIN, columnDragging, readColumnWidth, TERMINAL_MIN, widestColumn, writeColumnWidth } from '../../src/shared/columnWidth'

function memory(entries = {}) {
  const kept = new Map(Object.entries(entries))
  return {
    writes: 0,
    getItem: (key) => kept.get(key) ?? null,
    setItem(key, value) {
      this.writes += 1
      kept.set(key, value)
    },
    removeItem: (key) => kept.delete(key)
  }
}

const throwing = {
  getItem() {
    throw new Error('denied')
  },
  setItem() {
    throw new Error('denied')
  },
  removeItem() {
    throw new Error('denied')
  }
}

describe('width of the column', () => {
  it('stays within its limits and leaves the terminal its room', () => {
    expect(clampWidth(100)).toBe(COLUMN_MIN)
    expect(clampWidth(900)).toBe(COLUMN_MAX)
    expect(clampWidth(300.6)).toBe(301)
    expect(widestColumn(1280)).toBe(COLUMN_MAX)
    expect(widestColumn(800)).toBe(320)
    expect(widestColumn(600)).toBe(COLUMN_MIN)
  })

  it('has the same limits as the styles', () => {
    const probe = compileString("@use 'src/styles/variables' as *; a { width: $sidebar-width; min-width: $sidebar-min; max-width: $sidebar-max; left: $terminal-min }", { loadPaths: ['.'] })
    expect([...probe.css.matchAll(/: (\d+)px/g)].map(([, size]) => Number(size))).toEqual([COLUMN_DEFAULT, COLUMN_MIN, COLUMN_MAX, TERMINAL_MIN])
  })

  it('is read back as it was written', () => {
    const storage = memory()
    expect(readColumnWidth(storage)).toBe(COLUMN_DEFAULT)
    writeColumnWidth(360, storage)
    expect(readColumnWidth(storage)).toBe(360)
    clearColumnWidth(storage)
    expect(readColumnWidth(storage)).toBe(COLUMN_DEFAULT)
  })

  it('takes the usual width for an unreadable value, and a limit for one out of range', () => {
    expect(readColumnWidth(memory({ 'drover.columnWidth': 'wide' }))).toBe(COLUMN_DEFAULT)
    expect(readColumnWidth(memory({ 'drover.columnWidth': '' }))).toBe(COLUMN_DEFAULT)
    expect(readColumnWidth(memory({ 'drover.columnWidth': '12' }))).toBe(COLUMN_MIN)
    expect(readColumnWidth(memory({ 'drover.columnWidth': '4000' }))).toBe(COLUMN_MAX)
  })

  it('reports a storage that throws and goes on', () => {
    const report = vi.spyOn(console, 'error').mockImplementation(() => {})
    expect(readColumnWidth(throwing)).toBe(COLUMN_DEFAULT)
    writeColumnWidth(300, throwing)
    clearColumnWidth(throwing)
    expect(report).toHaveBeenCalledTimes(3)
    report.mockRestore()
  })
})

function setup({ chosen = 280, room = 1280 } = {}) {
  const page = { room }
  const column = {
    style: { width: `${chosen}px` },
    parentElement: {
      get clientWidth() {
        return page.room
      }
    },
    getBoundingClientRect: () => ({ width: Math.max(COLUMN_MIN, Math.min(Number.parseFloat(column.style.width), COLUMN_MAX, page.room - TERMINAL_MIN)) })
  }
  const storage = memory()
  const frames = []
  const settled = vi.fn()
  const resize = createColumnResize({
    column: () => column,
    storage,
    settled,
    schedule: (job) => frames.push(job),
    unschedule: (frame) => (frames[frame - 1] = null)
  })
  const paint = () => frames.splice(0).forEach((job) => job?.())
  const press = (key, held = {}) => {
    const event = { key, ...held, preventDefault: vi.fn(), stopPropagation: vi.fn() }
    resize.key(event)
    return event
  }
  return { page, column, storage, frames, settled, resize, paint, press }
}

describe('resizing the column', () => {
  beforeEach(() => (columnDragging.value = false))

  it('does nothing before the pointer has moved by three pixels', () => {
    const { column, storage, frames, settled, resize } = setup()
    resize.down({ clientX: 280 })
    resize.move({ clientX: 282 })
    expect(frames).toEqual([])
    expect(columnDragging.value).toBe(false)
    resize.up()
    expect(column.style.width).toBe('280px')
    expect(storage.writes).toBe(0)
    expect(settled).not.toHaveBeenCalled()
  })

  it('writes the width once a frame and saves it once a gesture', () => {
    const { column, storage, frames, resize, paint } = setup()
    resize.down({ clientX: 280 })
    resize.move({ clientX: 300 })
    resize.move({ clientX: 320 })
    expect(frames.length).toBe(1)
    expect(columnDragging.value).toBe(true)
    paint()
    expect(column.style.width).toBe('320px')
    resize.move({ clientX: 340 })
    expect(storage.writes).toBe(0)
    resize.up()
    paint()
    expect(column.style.width).toBe('340px')
    expect(columnDragging.value).toBe(false)
    expect(storage.writes).toBe(1)
    expect(readColumnWidth(storage)).toBe(340)
  })

  it('stops at the limits', () => {
    const { column, resize, paint } = setup({ room: 800 })
    resize.down({ clientX: 280 })
    resize.move({ clientX: 900 })
    paint()
    expect(column.style.width).toBe('320px')
    resize.move({ clientX: 0 })
    paint()
    expect(column.style.width).toBe('240px')
  })

  it('keeps the chosen width of a narrowed column that a gesture leaves as it was', () => {
    const { column, storage, resize, paint } = setup({ chosen: 480, room: 800 })
    resize.down({ clientX: 320 })
    resize.move({ clientX: 400 })
    paint()
    resize.up()
    expect(column.style.width).toBe('480px')
    expect(storage.writes).toBe(0)
    expect(columnDragging.value).toBe(false)
  })

  it('gives the previous width back on Escape, and keeps the key from the terminal', () => {
    const { column, storage, resize, paint, press } = setup()
    resize.down({ clientX: 280 })
    resize.move({ clientX: 340 })
    paint()
    const event = press('Escape')
    expect(event.preventDefault).toHaveBeenCalled()
    expect(event.stopPropagation).toHaveBeenCalled()
    expect(column.style.width).toBe('280px')
    expect(columnDragging.value).toBe(false)
    resize.move({ clientX: 360 })
    resize.up()
    paint()
    expect(column.style.width).toBe('280px')
    expect(storage.writes).toBe(0)
  })

  it('lets Escape through when the pointer has not moved', () => {
    const { resize, press } = setup()
    resize.down({ clientX: 280 })
    const event = press('Escape')
    expect(event.preventDefault).not.toHaveBeenCalled()
    expect(resize.pressed()).toBe(false)
  })

  it('gives the previous width back when the gesture is cancelled', () => {
    const { column, storage, resize, paint } = setup()
    resize.down({ clientX: 280 })
    resize.move({ clientX: 340 })
    resize.cancel()
    paint()
    expect(column.style.width).toBe('280px')
    expect(storage.writes).toBe(0)
  })

  it('moves by the keyboard, up to the limits, and goes back to the usual width', () => {
    const { column, storage, settled, press } = setup()
    press('ArrowRight')
    expect(column.style.width).toBe('288px')
    press('ArrowLeft')
    press('ArrowLeft')
    expect(column.style.width).toBe('272px')
    press('End')
    expect(column.style.width).toBe('480px')
    press('ArrowRight')
    expect(storage.writes).toBe(4)
    press('Home')
    expect(column.style.width).toBe('240px')
    expect(readColumnWidth(storage)).toBe(240)
    const enter = press('Enter')
    expect(enter.preventDefault).toHaveBeenCalled()
    expect(column.style.width).toBe('280px')
    expect(storage.getItem('drover.columnWidth')).toBeNull()
    expect(settled).toHaveBeenCalledTimes(6)
  })

  it('goes back to the usual width on a double click', () => {
    const { column, storage, resize } = setup({ chosen: 400 })
    writeColumnWidth(400, storage)
    resize.reset()
    expect(column.style.width).toBe('280px')
    expect(storage.getItem('drover.columnWidth')).toBeNull()
  })

  it('leaves alone other keys and keys held with a modifier', () => {
    const { column, press } = setup()
    for (const event of [press('a'), press('Escape'), press('ArrowRight', { altKey: true }), press('Enter', { ctrlKey: true })]) {
      expect(event.preventDefault).not.toHaveBeenCalled()
    }
    expect(column.style.width).toBe('280px')
  })
})

describe('a column that goes away during a drag', () => {
  it('leaves the terminals free to fit again', () => {
    let element = { style: { width: '' }, parentElement: { clientWidth: 1280 }, getBoundingClientRect: () => ({ width: 280 }) }
    const resize = createColumnResize({ column: () => element, storage: null, settled: () => {}, schedule: () => 1, unschedule: () => {} })
    resize.down({ clientX: 280 })
    resize.move({ clientX: 320 })
    expect(columnDragging.value).toBe(true)
    element = null
    resize.cancel()
    expect(columnDragging.value).toBe(false)
  })
})
