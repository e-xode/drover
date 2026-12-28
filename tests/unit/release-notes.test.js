import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { releaseNotes } from '../../scripts/release-notes.mjs'

const ROOT = join(import.meta.dirname, '..', '..')

const CHANGELOG = [
  '# Changelog',
  '',
  '## [Unreleased]',
  '',
  '- Not released.',
  '',
  '## [1.2.0] - 2026-01-02',
  '',
  '### Added',
  '',
  '- A first line that is wrapped',
  '  over two lines.',
  '- A second item.',
  '',
  'A paragraph wrapped',
  'in the source.',
  '',
  '  ```bash',
  '  one line',
  '  another line',
  '  ```',
  '',
  '| a | b |',
  '| --- | --- |',
  '',
  '## [1.1.0] - 2026-01-01',
  '',
  '- Older.',
  ''
].join('\n')

describe('releaseNotes', () => {
  it('returns the section of the version, up to the next one, without its heading', () => {
    const notes = releaseNotes(CHANGELOG, '1.2.0')

    expect(notes.startsWith('### Added\n')).toBe(true)
    expect(notes).not.toContain('Older.')
    expect(notes).not.toContain('Not released.')
    expect(notes).not.toContain('## [')
    expect(notes.endsWith('| --- | --- |\n')).toBe(true)
  })

  it('returns the last section up to the end of the file', () => {
    expect(releaseNotes(CHANGELOG, '1.1.0')).toBe('- Older.\n')
  })

  it('joins the lines wrapped in the source and leaves code and tables as they are', () => {
    const notes = releaseNotes(CHANGELOG, '1.2.0')

    expect(notes).toContain('- A first line that is wrapped over two lines.\n- A second item.\n')
    expect(notes).toContain('A paragraph wrapped in the source.\n')
    expect(notes).toContain('  ```bash\n  one line\n  another line\n  ```\n')
    expect(notes).toContain('| a | b |\n| --- | --- |\n')
  })

  it('refuses a version that has no section', () => {
    expect(() => releaseNotes(CHANGELOG, '1.3.0')).toThrow('no section for 1.3.0')
  })

  it('refuses the unreleased section and anything that is not X.Y.Z', () => {
    expect(() => releaseNotes(CHANGELOG, 'Unreleased')).toThrow('X.Y.Z')
    expect(() => releaseNotes(CHANGELOG, '1.2.0-rc.1')).toThrow('X.Y.Z')
    expect(() => releaseNotes(CHANGELOG, 'v1.2.0')).toThrow('X.Y.Z')
  })

  it('refuses a section without a date', () => {
    expect(() => releaseNotes('## [1.2.0]\n\n- Text.\n', '1.2.0')).toThrow('no date')
    expect(() => releaseNotes('## [1.2.0] - soon\n\n- Text.\n', '1.2.0')).toThrow('no date')
  })

  it('refuses a version that has two sections', () => {
    const twice = '## [1.2.0] - 2026-01-02\n\n- One.\n\n## [1.2.0] - 2026-01-01\n\n- Two.\n'

    expect(() => releaseNotes(twice, '1.2.0')).toThrow('2 sections for 1.2.0')
  })

  it('refuses an empty section, with or without headings', () => {
    expect(() => releaseNotes('## [1.2.0] - 2026-01-02\n\n## [1.1.0] - 2026-01-01\n\n- Older.\n', '1.2.0')).toThrow('is empty')
    expect(() => releaseNotes('## [1.2.0] - 2026-01-02\n\n### Added\n\n', '1.2.0')).toThrow('is empty')
  })

  it('does not take 1.2.0 for 1.2.01 nor for 11.2.0', () => {
    const near = '## [1.2.01] - 2026-01-02\n\n- Near.\n\n## [11.2.0] - 2026-01-01\n\n- Far.\n'

    expect(() => releaseNotes(near, '1.2.0')).toThrow('no section for 1.2.0')
  })

  it('finds dated notes for the version of the tree, or the unreleased section while it is being written', () => {
    const version = JSON.parse(readFileSync(join(ROOT, 'package.json'), 'utf8')).version
    const changelog = readFileSync(join(ROOT, 'CHANGELOG.md'), 'utf8')

    if (changelog.includes(`## [${version}]`)) {
      expect(releaseNotes(changelog, version)).toMatch(/^### /)
    } else {
      expect(changelog).toContain('## [Unreleased]')
    }
  })
})
