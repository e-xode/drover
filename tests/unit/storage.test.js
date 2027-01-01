import { readFileSync, readdirSync } from 'node:fs'
import { afterEach, describe, expect, it, vi } from 'vitest'

const SOURCES = new URL('../../src/', import.meta.url)
const REAL = {
  'drover.collapsed': '["m1"]',
  'drover.hidden': '["m1/api"]',
  'drover.seen': '{"m1/drv_api_claude_1":1}',
  'drover.quiet': '["m2"]',
  'drover.notices': '{"shown":false,"states":[]}',
  'drover.theme': '{"scheme":"dark","variables":{}}',
  'drover.keys': '{"agent":true,"shell":false}',
  'drover.keySkipped': 'missing',
  'drover.dictation': 'fr',
  'drover.sounds': '{"on":false,"off":[]}',
  'drover.dictationLimits': '{"silence":3,"longest":600}',
  'drover.transcripts': '[{"id":1,"at":4102444800000,"text":"kept words"}]'
}

function storageOf(entries) {
  const kept = new Map(Object.entries(entries))
  return {
    kept,
    getItem: (key) => kept.get(key) ?? null,
    setItem: (key, value) => kept.set(key, String(value)),
    removeItem: (key) => kept.delete(key)
  }
}

async function useEverything() {
  const collapsed = await import('../../src/shared/collapsed')
  const hidden = await import('../../src/shared/hidden')
  const seen = await import('../../src/shared/seen')
  const quiet = await import('../../src/shared/quiet')
  const notices = await import('../../src/shared/notices')
  const theme = await import('../../src/shared/theme')
  const keyRow = await import('../../src/shared/keyRow')
  const keySkipped = await import('../../src/shared/keySkipped')
  const dictation = await import('../../src/shared/dictationLanguage')
  const sounds = await import('../../src/shared/sounds')
  const limits = await import('../../src/shared/dictationLimits')
  const { transcripts } = await import('../../src/shared/transcripts')
  const read = [collapsed.readCollapsed(), hidden.readHidden(), seen.readSeen(), quiet.readQuiet(), keySkipped.readKeySkipped(), dictation.readDictationLanguage(), limits.readDictationLimits().silence]
  collapsed.writeCollapsed(['m3'])
  hidden.writeHidden(['m3/nightly'])
  seen.writeSeen({ 'm3/drv_nightly_claude_1': 2 })
  quiet.writeQuiet(['m3'])
  notices.writeNoticeSettings({ shown: true, states: ['done'] })
  theme.applyAppearance(theme.shippedAppearance('day'), { style: { setProperty: () => {} } })
  keyRow.toggleRow('claude')
  keySkipped.writeKeySkipped(false)
  dictation.writeDictationLanguage('en')
  sounds.writeSoundSettings({ on: true, off: ['sent'] })
  limits.writeDictationLimits({ silence: 10, longest: 120 })
  transcripts.remember('new words')
  return { read, after: collapsed.readCollapsed(), dictated: transcripts.entries.value.length }
}

async function demonstrationOr(flag) {
  const local = storageOf(REAL)
  vi.resetModules()
  vi.stubGlobal('localStorage', local)
  vi.stubGlobal('sessionStorage', storageOf(flag ? { 'drover.demo': '{}' } : {}))
  const used = await useEverything()
  return { local, ...used }
}

function sourcesUnder(directory) {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) =>
    entry.isDirectory() ? sourcesUnder(new URL(`${entry.name}/`, directory)) : [new URL(entry.name, directory)]
  )
}

describe('what the interface keeps on the device', () => {
  afterEach(() => vi.unstubAllGlobals())

  it('is left byte for byte as it was by the demonstration, which keeps its own in memory', async () => {
    const { local, read, after, dictated } = await demonstrationOr(true)
    expect(Object.fromEntries(local.kept)).toEqual(REAL)
    expect(read).toEqual([['m3'], ['m1/notes'], { 'm1/drv_docs_opencode_1': 1002 }, ['m4'], false, 'auto', 6])
    expect(after).toEqual(['m3'])
    expect(dictated).toBe(4)
  })

  it('is read and written outside the demonstration', async () => {
    const { local, read } = await demonstrationOr(false)
    expect(read[0]).toEqual(['m1'])
    expect(local.kept.get('drover.collapsed')).toBe('["m3"]')
    expect(local.kept.has('drover.keySkipped')).toBe(false)
    expect(read[5]).toBe('fr')
    expect(local.kept.get('drover.dictation')).toBe('en')
    expect(read[6]).toBe(3)
    expect(local.kept.get('drover.dictationLimits')).toBe('{"silence":10,"longest":120}')
    expect(local.kept.get('drover.transcripts')).toContain('new words')
  })

  it('is reached through one module only', () => {
    const direct = sourcesUnder(SOURCES)
      .filter((file) => /\.(js|vue)$/.test(file.pathname) && readFileSync(file, 'utf8').includes('localStorage'))
      .map((file) => file.pathname.slice(SOURCES.pathname.length))
    expect(direct).toEqual(['shared/storage.js'])
  })
})
