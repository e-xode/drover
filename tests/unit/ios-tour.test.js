import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { insertTour } from '../../scripts/ios-tour.mjs'

const ROOT = fileURLToPath(new URL('../..', import.meta.url))
const PAGE = '<head>\n    <script src="/theme-boot.js"></script>\n  </head>\n'
const OWN_FILES = ['.github/workflows/ios-simulator.yml', 'scripts/ios-tour.mjs', 'scripts/ios-tour/tour.js']

function filesUnder(folder) {
  return readdirSync(join(ROOT, folder), { recursive: true })
    .map((name) => join(folder, name))
    .filter((path) => statSync(join(ROOT, path)).isFile())
}

describe('the tour of the demonstration in the iOS simulator', () => {
  let dist
  const page = () => readFileSync(join(dist, 'index.html'), 'utf8')

  beforeEach(() => {
    dist = mkdtempSync(join(tmpdir(), 'drover-ios-tour-'))
    writeFileSync(join(dist, 'index.html'), PAGE)
  })

  afterEach(() => rmSync(dist, { recursive: true, force: true }))

  it('adds its script to the built page, before the theme', () => {
    insertTour(dist)
    expect(page()).toBe('<head>\n    <script src="/ios-tour.js"></script>\n    <script src="/theme-boot.js"></script>\n  </head>\n')
    expect(readFileSync(join(dist, 'ios-tour.js'), 'utf8')).toBe(readFileSync(join(ROOT, 'scripts/ios-tour/tour.js'), 'utf8'))
  })

  it('changes nothing the second time', () => {
    insertTour(dist)
    const once = page()
    insertTour(dist)
    expect(page()).toBe(once)
  })

  it('fails when the page has no place for it', () => {
    writeFileSync(join(dist, 'index.html'), '<head></head>')
    expect(() => insertTour(dist)).toThrow('theme-boot.js')
    expect(existsSync(join(dist, 'ios-tour.js'))).toBe(false)
  })

  it('is named by nothing that builds what is released', () => {
    const others = [...filesUnder('.github/workflows'), ...filesUnder('scripts'), 'package.json', 'vite.config.js', 'src-tauri/tauri.conf.json', 'src-tauri/tauri.linux.conf.json'].filter((path) => !OWN_FILES.includes(path))
    expect(others).toContain('.github/workflows/installers.yml')
    expect(others.filter((path) => readFileSync(join(ROOT, path), 'utf8').includes('ios-tour'))).toEqual([])
  })
})
