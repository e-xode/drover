import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { createHash } from 'node:crypto'
import { deflateRawSync } from 'node:zlib'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { LIBRARIES, MODEL, download, place, placeIn, unpack, zipEntries } from '../../scripts/fetch-voice.mjs'

const sha256 = (content) => createHash('sha256').update(content).digest('hex')
const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8')

function zip(files, { method = 8 } = {}) {
  const locals = []
  const listed = []
  let offset = 0
  for (const [name, text] of Object.entries(files)) {
    const plain = Buffer.from(text)
    const packed = method === 8 ? deflateRawSync(plain) : plain
    const label = Buffer.from(name)
    const local = Buffer.alloc(30)
    local.writeUInt32LE(0x04034b50, 0)
    local.writeUInt16LE(method, 8)
    local.writeUInt32LE(packed.length, 18)
    local.writeUInt32LE(plain.length, 22)
    local.writeUInt16LE(label.length, 26)
    const entry = Buffer.alloc(46)
    entry.writeUInt32LE(0x02014b50, 0)
    entry.writeUInt16LE(method, 10)
    entry.writeUInt32LE(packed.length, 20)
    entry.writeUInt32LE(plain.length, 24)
    entry.writeUInt16LE(label.length, 28)
    entry.writeUInt32LE(offset, 42)
    locals.push(local, label, packed)
    listed.push(entry, label)
    offset += 30 + label.length + packed.length
  }
  const directory = Buffer.concat(listed)
  const end = Buffer.alloc(22)
  end.writeUInt32LE(0x06054b50, 0)
  end.writeUInt16LE(Object.keys(files).length, 8)
  end.writeUInt16LE(Object.keys(files).length, 10)
  end.writeUInt32LE(directory.length, 12)
  end.writeUInt32LE(offset, 16)
  return Buffer.concat([...locals, directory, end])
}

let home
let folder

beforeEach(() => {
  home = mkdtempSync(join(tmpdir(), 'drover-voice-'))
  folder = join(home, 'voice')
  mkdirSync(folder)
})

afterEach(() => rmSync(home, { recursive: true, force: true }))

describe('the zip reader of the keyword detector', () => {
  it('reads stored and deflated files', () => {
    for (const method of [0, 8]) {
      const [entry] = zipEntries(zip({ 'a/b.txt': 'words words words' }, { method }))
      expect(entry.name).toBe('a/b.txt')
      expect(entry.read().toString()).toBe('words words words')
    }
    expect(() => zipEntries(Buffer.alloc(64))).toThrow('not a zip')
  })

  it('refuses an archive with a path that leaves its folder, before writing anything', () => {
    for (const name of ['../evil', 'a/../../evil', '/etc/evil', 'a\\..\\evil', 'C:/evil', '..']) {
      expect(() => unpack(zip({ 'good.txt': 'good', [name]: 'evil' }), folder, (entry) => entry)).toThrow('leave')
      expect(() => placeIn(folder, name)).toThrow('leave')
    }
    expect(readdirSync(folder)).toEqual([])
    expect(existsSync(join(home, 'evil'))).toBe(false)
  })

  it('refuses a file that is longer than the archive says', () => {
    const archive = zip({ 'a.txt': 'x'.repeat(100) })
    archive.writeUInt32LE(10, archive.indexOf(Buffer.from([0x50, 0x4b, 0x01, 0x02])) + 24)
    expect(() => zipEntries(archive)[0].read()).toThrow()
  })
})

describe('what a build places beside the application', () => {
  const model = zip({ [`${MODEL.name}/am/final.mdl`]: 'model' })
  const files = { 'libvosk.so': sha256('library') }

  it('takes the named libraries and the model, and removes what an earlier build left', () => {
    writeFileSync(join(folder, 'README'), 'kept')
    writeFileSync(join(folder, 'old.dll'), 'old')
    place(folder, zip({ 'vosk/libvosk.so': 'library', 'vosk/__init__.py': 'code' }), model, files)
    expect(readdirSync(folder).sort()).toEqual(['README', 'libvosk.so', MODEL.name])
    expect(readFileSync(join(folder, MODEL.name, 'am', 'final.mdl'), 'utf8')).toBe('model')
  })

  it('stops on a library that is altered or missing', () => {
    expect(() => place(folder, zip({ 'vosk/libvosk.so': 'altered' }), model, files)).toThrow('pinned')
    expect(() => place(folder, zip({ 'vosk/other.so': 'library' }), model, files)).toThrow('not in the archive')
  })

  it('keeps a download only when it has its pinned SHA-256', async () => {
    const wanted = { url: 'https://downloads.example.test/a', file: 'a.zip', sha256: sha256('content') }
    const answer = (text) => ({ ok: true, url: wanted.url, arrayBuffer: async () => Buffer.from(text) })
    const silenced = vi.spyOn(console, 'error').mockImplementation(() => {})
    await expect(download(wanted, home, async () => answer('other'))).rejects.toThrow('pinned')
    expect(existsSync(join(home, 'a.zip'))).toBe(false)
    const request = vi.fn(async () => answer('content'))
    await download(wanted, home, request)
    await download(wanted, home, request)
    expect(request).toHaveBeenCalledOnce()
    silenced.mockRestore()
  })

  it('pins the same libraries and model as the application and the phone', () => {
    const vosk = read('crates/drover-voice/src/vosk.rs')
    for (const { files: listed, sha256: archive, url } of Object.values(LIBRARIES)) {
      expect(url).toMatch(/^https:\/\//)
      expect(archive).toMatch(/^[0-9a-f]{64}$/)
      for (const [name, expected] of Object.entries(listed)) {
        expect(vosk).toMatch(new RegExp(`"${name.replace(/[+.]/g, '\\$&')}",\\s*"${expected}"`))
      }
    }
    expect(vosk).toContain(`pub const MODEL: &str = "${MODEL.name}";`)
    expect(read('scripts/fetch-keyword.sh')).toContain(MODEL.sha256)
  })

  it('is what the desktop packages build with and carry', () => {
    for (const platform of ['linux', 'windows']) {
      const config = JSON.parse(read(`src-tauri/tauri.${platform}.conf.json`))
      expect(config.build.beforeBuildCommand).toBe('npm run build:desktop')
      expect(config.bundle.resources).toEqual({ 'voice/': 'voice/' })
    }
    expect(JSON.parse(read('package.json')).scripts['build:desktop']).toBe('node scripts/fetch-voice.mjs && vite build')
    expect(read('.gitignore')).toContain('src-tauri/voice/*\n!src-tauri/voice/README\n')
  })
})
