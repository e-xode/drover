import { readFileSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

const ROOT = fileURLToPath(new URL('../..', import.meta.url))
const FOLDER = join(ROOT, 'src-tauri/ios/AppIcon')
const TRUECOLOUR_WITHOUT_ALPHA = 2

function header(name) {
  const bytes = readFileSync(join(FOLDER, name))
  return { width: bytes.readUInt32BE(16), height: bytes.readUInt32BE(20), colour: bytes[25], transparency: bytes.includes('tRNS') }
}

function announcedSide(name) {
  const [, points, scale] = name.match(/^AppIcon-([\d.]+)(?:x[\d.]+)?@(\d)x/)
  return Number(points) * Number(scale)
}

describe('the iPhone icons sent to Apple', () => {
  const names = readdirSync(FOLDER)

  it('holds the eighteen sizes of the generated project, the store one included', () => {
    expect(names).toHaveLength(18)
    expect(header('AppIcon-512@2x.png')).toMatchObject({ width: 1024, height: 1024 })
  })

  it.each(names)('%s has its announced size and no transparency', (name) => {
    const side = announcedSide(name)

    expect(header(name)).toEqual({ width: side, height: side, colour: TRUECOLOUR_WITHOUT_ALPHA, transparency: false })
  })

  it('are copied into the generated project before the build', () => {
    const workflow = readFileSync(join(ROOT, '.github/workflows/app-store.yml'), 'utf8')
    const copy = workflow.indexOf('cp src-tauri/ios/AppIcon/*.png')

    expect(copy).toBeGreaterThan(workflow.indexOf('tauri -- icon src-tauri/icons/icon.png'))
    expect(copy).toBeLessThan(workflow.indexOf('tauri -- ios build'))
  })
})
