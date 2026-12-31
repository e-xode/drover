import { createHash } from 'node:crypto'
import { mkdirSync, readdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve, sep } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { inflateRawSync } from 'node:zlib'

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..')
const KEPT = 'README'
const ATTEMPTS = 4
const WAIT_MS = 600_000
const WHEELS = 'https://files.pythonhosted.org/packages'

export const MODEL = {
  name: 'vosk-model-small-fr-0.22',
  file: 'keyword-model.zip',
  sha256: 'cabf6180e177eb9b3a9a9d43a437bd5e549f3a7d09525e5d69a3fed787be12ad',
  url: 'https://alphacephei.com/vosk/models/vosk-model-small-fr-0.22.zip'
}

export const LIBRARIES = {
  linux: {
    file: 'vosk-linux.whl',
    sha256: '25e025093c4399d7278f543568ed8cc5460ac3a4bf48c23673ace1e25d26619f',
    url: `${WHEELS}/fc/ca/83398cfcd557360a3d7b2d732aee1c5f6999f68618d1645f38d53e14c9ff/vosk-0.3.45-py3-none-manylinux_2_12_x86_64.manylinux2010_x86_64.whl`,
    files: {
      'libvosk.so': '85c4654de3acdeb99abab86eeb2a6e603927d37089597c0fcc33d8638dc2ccaf'
    }
  },
  win32: {
    file: 'vosk-windows.whl',
    sha256: '6994ddc68556c7e5730c3b6f6bad13320e3519b13ce3ed2aa25a86724e7c10ac',
    url: `${WHEELS}/c0/4c/deb0861f7da9696f8a255f1731bb73e9412cca29c4b3888a3fcb2a930a59/vosk-0.3.45-py3-none-win_amd64.whl`,
    files: {
      'libgcc_s_seh-1.dll': '201bf8a54ebb490f93ea4beb20740a483bf67036b90b5720f32d0c746a72d1e9',
      'libwinpthread-1.dll': '92caeb8a4ea281c674003462a233f3b445b685b0a6f93eb11254feda2dda9cde',
      'libstdc++-6.dll': 'a1d96a848a567d7657e152cfe92e2fd62da412968cc11ec8bdb04bf20ebc5747',
      'libvosk.dll': '9331c2f6a32cf77141af27c9750e79532718f51bbc2e3cea3c60f14ca4251e4e'
    }
  }
}

function digest(content) {
  return createHash('sha256').update(content).digest('hex')
}

function pinned(content, expected, name) {
  if (digest(content) !== expected) {
    throw new Error(`${name} does not have its pinned SHA-256`)
  }
  return content
}

function directoryEnd(archive) {
  for (let at = archive.length - 22; at >= Math.max(0, archive.length - 22 - 0xffff); at--) {
    if (archive.readUInt32LE(at) === 0x06054b50) {
      return at
    }
  }
  throw new Error('not a zip archive')
}

function content(archive, { name, method, packed, size, local }) {
  if (archive.readUInt32LE(local) !== 0x04034b50) {
    throw new Error(`${name} is not where the archive says`)
  }
  const start = local + 30 + archive.readUInt16LE(local + 26) + archive.readUInt16LE(local + 28)
  const stored = archive.subarray(start, start + packed)
  if (method !== 0 && method !== 8) {
    throw new Error(`${name} is packed in a way that is not read`)
  }
  const opened = method === 8 ? inflateRawSync(stored, { maxOutputLength: size || 1 }) : stored
  if (opened.length !== size) {
    throw new Error(`${name} does not have the size the archive says`)
  }
  return opened
}

export function zipEntries(archive) {
  const end = directoryEnd(archive)
  let at = archive.readUInt32LE(end + 16)
  return Array.from({ length: archive.readUInt16LE(end + 10) }, () => {
    if (archive.readUInt32LE(at) !== 0x02014b50) {
      throw new Error('the list of the archive is damaged')
    }
    const nameLength = archive.readUInt16LE(at + 28)
    const entry = {
      name: archive.toString('utf8', at + 46, at + 46 + nameLength),
      method: archive.readUInt16LE(at + 10),
      packed: archive.readUInt32LE(at + 20),
      size: archive.readUInt32LE(at + 24),
      local: archive.readUInt32LE(at + 42)
    }
    at += 46 + nameLength + archive.readUInt16LE(at + 30) + archive.readUInt16LE(at + 32)
    return { name: entry.name, read: () => content(archive, entry) }
  })
}

export function placeIn(folder, name) {
  const root = resolve(folder)
  const target = resolve(root, name)
  const parts = name.split('/')
  if (/[\\:\0]/.test(name) || parts[0] === '' || parts.includes('..') || !target.startsWith(root + sep)) {
    throw new Error(`${name} would leave its folder`)
  }
  return target
}

export function unpack(archive, folder, wanted) {
  const entries = zipEntries(archive)
  for (const { name } of entries) {
    placeIn(folder, name)
  }
  const written = []
  for (const { name, read } of entries) {
    const kept = name.endsWith('/') ? null : wanted(name)
    if (kept) {
      const target = placeIn(folder, kept)
      mkdirSync(dirname(target), { recursive: true })
      writeFileSync(target, read())
      written.push(kept)
    }
  }
  return written
}

function held(path, expected) {
  try {
    const content = readFileSync(path)
    return digest(content) === expected ? content : null
  } catch (err) {
    if (err.code === 'ENOENT') {
      return null
    }
    throw err
  }
}

export async function download({ url, sha256, file }, cache, request = fetch) {
  const path = join(cache, file)
  const kept = held(path, sha256)
  if (kept) {
    return kept
  }
  for (let attempt = 1; ; attempt++) {
    try {
      const answer = await request(url, { signal: AbortSignal.timeout(WAIT_MS) })
      if (!answer.ok || (answer.url && !answer.url.startsWith('https:'))) {
        throw new Error(`${url} answered ${answer.status}`)
      }
      const content = pinned(Buffer.from(await answer.arrayBuffer()), sha256, file)
      mkdirSync(cache, { recursive: true })
      writeFileSync(`${path}.part`, content)
      renameSync(`${path}.part`, path)
      return content
    } catch (err) {
      if (attempt === ATTEMPTS) {
        throw err
      }
      console.error(err)
    }
  }
}

function emptied(folder) {
  mkdirSync(folder, { recursive: true })
  for (const name of readdirSync(folder)) {
    if (name !== KEPT) {
      rmSync(join(folder, name), { recursive: true, force: true })
    }
  }
}

export function place(folder, wheel, model, files) {
  emptied(folder)
  const libraries = unpack(wheel, folder, (name) => {
    const short = name.replace(/^vosk\//, '')
    return Object.hasOwn(files, short) ? short : null
  })
  for (const [name, expected] of Object.entries(files)) {
    if (!libraries.includes(name)) {
      throw new Error(`${name} is not in the archive`)
    }
    pinned(readFileSync(join(folder, name)), expected, name)
  }
  if (!unpack(model, folder, (name) => (name.startsWith(`${MODEL.name}/`) ? name : null)).length) {
    throw new Error('the model is not in its archive')
  }
}

async function main() {
  const library = process.arch === 'x64' ? LIBRARIES[process.platform] : undefined
  if (!library) {
    throw new Error(`there is no keyword detector for ${process.platform} ${process.arch}`)
  }
  const cache = join(process.env.CARGO_TARGET_DIR || join(ROOT, 'target'), 'voice')
  const wheel = await download(library, cache)
  const model = await download(MODEL, cache)
  place(join(ROOT, 'src-tauri', 'voice'), wheel, model, library.files)
  process.stdout.write('Keyword detector and its French model placed in src-tauri/voice\n')
}

if (import.meta.url === pathToFileURL(process.argv[1] || '').href) {
  await main()
}
