import { existsSync, readFileSync, readdirSync } from 'node:fs'
import { basename, dirname, join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'
import { parseArgs } from 'node:util'

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..')
const API = 'https://androidpublisher.googleapis.com/androidpublisher/v3/applications'
const UPLOAD = 'https://androidpublisher.googleapis.com/upload/androidpublisher/v3/applications'
const PUBLISHER_SCOPE = 'https://www.googleapis.com/auth/androidpublisher'
const CLOUD_SCOPE = 'https://www.googleapis.com/auth/cloud-platform'
const STATUSES = ['draft', 'completed']
const TRACK = 'internal'
const PNG_SIGNATURE = '89504e470d0a1a0a'
const PNG_RGB = 2
const PNG_RGBA = 6

export const TEXTS = {
  title: { file: 'title.txt', max: 30 },
  shortDescription: { file: 'short-description.txt', max: 80 },
  fullDescription: { file: 'full-description.txt', max: 4000 },
  releaseNotes: { file: 'release-notes.txt', max: 500 }
}

export const IMAGES = {
  icon: { file: 'icon.png', width: 512, height: 512, colour: PNG_RGBA, maxBytes: 1024 * 1024 },
  featureGraphic: { file: 'feature-graphic.png', width: 1024, height: 500, colour: PNG_RGB, maxBytes: Infinity }
}

const SCREENSHOTS = { directory: 'phone-screenshots', type: 'phoneScreenshots', min: 2, max: 8 }

function readText(directory, { file, max }) {
  const text = readFileSync(join(directory, file), 'utf8').trim()
  const length = [...text].length
  if (length === 0 || length > max) {
    throw new Error(`${join(directory, file)}: ${length} characters, between 1 and ${max} wanted`)
  }
  return text
}

function readImage(directory, { file, width, height, colour, maxBytes }) {
  const path = join(directory, file)
  const bytes = readFileSync(path)
  const png = bytes.subarray(0, 8).toString('hex') === PNG_SIGNATURE
  if (!png || bytes.readUInt32BE(16) !== width || bytes.readUInt32BE(20) !== height || bytes[24] !== 8 || bytes[25] !== colour) {
    throw new Error(`${path}: a ${width} x ${height} PNG ${colour === PNG_RGBA ? 'with' : 'without'} transparency is wanted`)
  }
  if (bytes.length > maxBytes) {
    throw new Error(`${path}: ${bytes.length} bytes, ${maxBytes} at most`)
  }
  return path
}

function readScreenshots(directory) {
  const folder = join(directory, SCREENSHOTS.directory)
  if (!existsSync(folder)) {
    return []
  }
  const files = readdirSync(folder).filter((name) => name.endsWith('.png')).sort()
  if (files.length < SCREENSHOTS.min || files.length > SCREENSHOTS.max) {
    throw new Error(`${folder}: ${files.length} screenshots, between ${SCREENSHOTS.min} and ${SCREENSHOTS.max} wanted`)
  }
  return files.map((name) => ({ type: SCREENSHOTS.type, path: join(folder, name) }))
}

export function readListing(directory) {
  const details = JSON.parse(readFileSync(join(directory, 'details.json'), 'utf8'))
  const languages = readdirSync(join(directory, 'listings')).sort()
  if (!languages.includes(details.defaultLanguage)) {
    throw new Error(`no listing for the default language ${details.defaultLanguage}`)
  }
  const locales = languages.map((language) => {
    const folder = join(directory, 'listings', language)
    const texts = Object.fromEntries(Object.entries(TEXTS).map(([name, rule]) => [name, readText(folder, rule)]))
    const images = Object.entries(IMAGES).map(([type, rule]) => ({ type, path: readImage(folder, rule) }))
    return { language, ...texts, images: [...images, ...readScreenshots(folder)] }
  })
  return { details, locales }
}

export function readBundle(path) {
  const name = basename(path)
  if (!name.endsWith('.aab')) {
    throw new Error(`${name} is not an app bundle`)
  }
  if (name.includes('-testkey')) {
    throw new Error(`${name} is signed with a test key: Google Play would take that key for the upload key`)
  }
  return readFileSync(path)
}

export function androidPackage(identifier) {
  return identifier.replaceAll('-', '_')
}

export function trackName(wanted, available) {
  return wanted === 'internal' && !available.includes('internal') && available.includes('qa') ? 'qa' : wanted
}

export function createRequest(fetcher) {
  return async (url, { method = 'GET', headers = {}, json, body } = {}) => {
    const response = await fetcher(url, {
      method,
      headers: json === undefined ? headers : { ...headers, 'content-type': 'application/json' },
      body: json === undefined ? body : JSON.stringify(json)
    })
    const text = await response.text()
    if (!response.ok) {
      const { origin, pathname } = new URL(url)
      throw new Error(`${method} ${origin}${pathname}: ${response.status} ${text.slice(0, 2000)}`)
    }
    return text ? JSON.parse(text) : {}
  }
}

export async function accessToken(env, request) {
  if (env.PLAY_ACCESS_TOKEN) {
    return env.PLAY_ACCESS_TOKEN
  }
  const provider = env.PLAY_WORKLOAD_IDENTITY_PROVIDER
  const account = env.PLAY_SERVICE_ACCOUNT
  if (!provider || !account || !env.ACTIONS_ID_TOKEN_REQUEST_URL || !env.ACTIONS_ID_TOKEN_REQUEST_TOKEN) {
    throw new Error('no Google identity: see docs/google-play.md')
  }
  const identity = await request(
    `${env.ACTIONS_ID_TOKEN_REQUEST_URL}&audience=${encodeURIComponent(`https://iam.googleapis.com/${provider}`)}`,
    { headers: { authorization: `bearer ${env.ACTIONS_ID_TOKEN_REQUEST_TOKEN}` } }
  )
  const federated = await request('https://sts.googleapis.com/v1/token', {
    method: 'POST',
    json: {
      grantType: 'urn:ietf:params:oauth:grant-type:token-exchange',
      audience: `//iam.googleapis.com/${provider}`,
      scope: CLOUD_SCOPE,
      requestedTokenType: 'urn:ietf:params:oauth:token-type:access_token',
      subjectToken: identity.value,
      subjectTokenType: 'urn:ietf:params:oauth:token-type:jwt'
    }
  })
  const impersonated = await request(
    `https://iamcredentials.googleapis.com/v1/projects/-/serviceAccounts/${encodeURIComponent(account)}:generateAccessToken`,
    { method: 'POST', headers: { authorization: `Bearer ${federated.access_token}` }, json: { scope: [PUBLISHER_SCOPE] } }
  )
  return impersonated.accessToken
}

async function sendBundle({ request, headers, packageName, edit, bundle, track, status, listing }) {
  const uploaded = await request(`${UPLOAD}/${packageName}/edits/${edit}/bundles?uploadType=media`, {
    method: 'POST',
    headers: { ...headers, 'content-type': 'application/octet-stream' },
    body: bundle
  })
  const { tracks = [] } = await request(`${API}/${packageName}/edits/${edit}/tracks`, { headers })
  const name = trackName(track, tracks.map((entry) => entry.track))
  const release = {
    versionCodes: [String(uploaded.versionCode)],
    status,
    releaseNotes: listing.locales.map(({ language, releaseNotes }) => ({ language, text: releaseNotes }))
  }
  await request(`${API}/${packageName}/edits/${edit}/tracks/${name}`, { method: 'PUT', headers, json: { track: name, releases: [release] } })
  return `version code ${uploaded.versionCode} on track ${name}, ${status}`
}

async function sendListing({ request, headers, packageName, edit, listing }) {
  for (const { language, title, shortDescription, fullDescription, images } of listing.locales) {
    const base = `/${packageName}/edits/${edit}/listings/${language}`
    await request(`${API}${base}`, { method: 'PUT', headers, json: { language, title, shortDescription, fullDescription } })
    for (const type of new Set(images.map((image) => image.type))) {
      await request(`${API}${base}/${type}`, { method: 'DELETE', headers })
    }
    for (const { type, path } of images) {
      await request(`${UPLOAD}${base}/${type}?uploadType=media`, {
        method: 'POST',
        headers: { ...headers, 'content-type': 'image/png' },
        body: readFileSync(path)
      })
    }
  }
  await request(`${API}/${packageName}/edits/${edit}/details`, { method: 'PATCH', headers, json: listing.details })
  return `store listing of the whole application, on every track, in ${listing.locales.map((locale) => locale.language).join(', ')}`
}

export async function publish({ request, token, packageName, bundle, track, status, listing, withListing, commit }) {
  if (track !== TRACK) {
    throw new Error(`track ${track} refused: only the ${TRACK} test track is sent from here`)
  }
  if (!STATUSES.includes(status)) {
    throw new Error(`unknown release status ${status}`)
  }
  const headers = { authorization: `Bearer ${token}` }
  const { id: edit } = await request(`${API}/${packageName}/edits`, { method: 'POST', headers, json: {} })
  const sent = []
  let open = true
  try {
    if (bundle) {
      sent.push(await sendBundle({ request, headers, packageName, edit, bundle, track, status, listing }))
    }
    if (withListing) {
      sent.push(await sendListing({ request, headers, packageName, edit, listing }))
    }
    await request(`${API}/${packageName}/edits/${edit}:validate`, { method: 'POST', headers })
    if (commit) {
      await request(`${API}/${packageName}/edits/${edit}:commit`, { method: 'POST', headers })
      open = false
    }
  } finally {
    if (open) {
      await request(`${API}/${packageName}/edits/${edit}`, { method: 'DELETE', headers }).catch((err) => console.error(err))
    }
  }
  return { sent, committed: commit }
}

async function main() {
  const { values } = parseArgs({
    options: {
      aab: { type: 'string' },
      listing: { type: 'boolean', default: false },
      commit: { type: 'boolean', default: false },
      track: { type: 'string', default: 'internal' },
      status: { type: 'string', default: 'draft' }
    }
  })
  if (!values.aab && !values.listing) {
    throw new Error('usage: play-publish.mjs [--aab <file>] [--listing] [--track internal] [--status draft|completed] [--commit]')
  }
  const listing = readListing(join(ROOT, 'store', 'google-play'))
  const bundle = values.aab ? readBundle(values.aab) : null
  const request = createRequest(fetch)
  const result = await publish({
    request,
    token: await accessToken(process.env, request),
    packageName: androidPackage(JSON.parse(readFileSync(join(ROOT, 'src-tauri', 'tauri.conf.json'), 'utf8')).identifier),
    bundle,
    track: values.track,
    status: values.status,
    listing,
    withListing: values.listing,
    commit: values.commit
  })
  const outcome = result.committed ? 'Committed to Google Play' : 'Accepted by Google Play and discarded (no --commit)'
  process.stdout.write(`${outcome}: ${result.sent.join('; ')}\n`)
}

if (import.meta.url === pathToFileURL(process.argv[1] || '').href) {
  main().catch((err) => {
    console.error(err)
    process.exitCode = 1
  })
}
