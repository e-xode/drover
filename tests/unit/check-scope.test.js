import { readFileSync, readdirSync } from 'node:fs'
import { dirname, join, relative, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { reachesRust } from '../../scripts/check-scope.mjs'

const ROOT = fileURLToPath(new URL('../..', import.meta.url))
const EMBEDDED = /include_(?:str|bytes)!\(\s*"(\.\.\/[^"]+)"/g

function rustFiles(folder) {
  return readdirSync(join(ROOT, folder), { recursive: true })
    .filter((name) => name.endsWith('.rs'))
    .map((name) => join(folder, name))
}

describe('what a pull request has to check', () => {
  it('leaves the Rust code out of a change to the interface, its tests or its documents', () => {
    expect(reachesRust(['src/components/ControlBar.vue', 'tests/unit/send.test.js', 'tests/browser/bar.test.js', 'docs/building.md', 'CHANGELOG.md', 'index.html'])).toBe(false)
  })

  it.each([
    'crates/drover-core/src/tmux.rs',
    'src-tauri/tauri.conf.json',
    'themes/night.json',
    'scripts/check.sh',
    'tests/sshd/Dockerfile',
    '.github/workflows/checks.yml',
    'package.json',
    'vite.config.js',
    'package-lock.json',
    'Cargo.lock',
    'THIRD_PARTY_NOTICES.txt',
    'something/new.txt'
  ])('checks the Rust code for %s, alone or among interface files', (path) => {
    expect(reachesRust([path])).toBe(true)
    expect(reachesRust(['src/App.vue', path])).toBe(true)
  })

  it('checks everything when it cannot tell what changed', () => {
    expect(reachesRust([])).toBe(true)
  })

  it('checks the Rust code for every file the Rust code embeds', () => {
    const embedded = [...rustFiles('crates'), ...rustFiles('src-tauri/src')].flatMap((file) =>
      [...readFileSync(join(ROOT, file), 'utf8').matchAll(EMBEDDED)].map(([, path]) => relative(ROOT, resolve(ROOT, dirname(file), path)))
    )
    expect(embedded.length).toBeGreaterThan(5)
    expect(embedded.filter((path) => !reachesRust([path]))).toEqual([])
  })
})
