import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { afterEach, describe, expect, it } from 'vitest'
import { accessToken, androidPackage, publish, readBundle, readListing, trackName } from '../../scripts/play-publish.mjs'

const STORE = join(import.meta.dirname, '..', '..', 'store', 'google-play')
const scratch = []

function copyOfStore() {
  const directory = mkdtempSync(join(tmpdir(), 'drover-store-'))
  scratch.push(directory)
  cpSync(STORE, directory, { recursive: true })
  return directory
}

function recorder(answers = {}) {
  const calls = []
  const request = async (url, options = {}) => {
    calls.push({ url, ...options })
    const failing = Object.keys(answers).find((part) => url.includes(part) && answers[part] instanceof Error)
    if (failing) {
      throw answers[failing]
    }
    const known = Object.keys(answers).find((part) => url.includes(part))
    return known ? answers[known] : {}
  }
  return { calls, request }
}

function summary(calls) {
  return calls.map(({ method = 'GET', url }) => `${method} ${url.replace(/^https:\/\/androidpublisher\.googleapis\.com/, '').replace('/androidpublisher/v3/applications/net.e_xode.drover', '')}`)
}

const LISTING = {
  details: { defaultLanguage: 'fr-FR' },
  locales: [{ language: 'fr-FR', title: 'T', shortDescription: 'S', fullDescription: 'F', releaseNotes: 'N', images: [] }]
}

function order(overrides = {}) {
  return {
    token: 'token',
    packageName: 'net.e_xode.drover',
    bundle: Buffer.from('bundle'),
    track: 'internal',
    status: 'draft',
    listing: LISTING,
    withListing: false,
    commit: false,
    ...overrides
  }
}

afterEach(() => {
  scratch.splice(0).forEach((directory) => rmSync(directory, { recursive: true, force: true }))
})

describe('store listing of the repository', () => {
  it('fits the limits of Google Play in every language', () => {
    const listing = readListing(STORE)
    expect(listing.locales.map((locale) => locale.language)).toEqual(['en-US', 'fr-FR'])
    expect(listing.details.contactWebsite).toBe('https://drover.e-xode.net')
    expect(listing.locales.every((locale) => locale.images.length === 2)).toBe(true)
  })

  it('refuses a title that is too long', () => {
    const directory = copyOfStore()
    writeFileSync(join(directory, 'listings', 'en-US', 'title.txt'), 'x'.repeat(31))
    expect(() => readListing(directory)).toThrow(/31 characters/)
  })

  it('refuses an icon of the wrong size and a default language without a listing', () => {
    const directory = copyOfStore()
    cpSync(join(directory, 'listings', 'en-US', 'feature-graphic.png'), join(directory, 'listings', 'en-US', 'icon.png'))
    expect(() => readListing(directory)).toThrow(/512 x 512/)
    const other = copyOfStore()
    writeFileSync(join(other, 'details.json'), '{"defaultLanguage":"de-DE"}')
    expect(() => readListing(other)).toThrow(/de-DE/)
  })
})

describe('app bundle', () => {
  it('refuses a bundle signed with the test key, and a file that is not a bundle', () => {
    expect(() => readBundle('/nowhere/drover-1.2.3-aarch64-testkey.aab')).toThrow(/test key/)
    expect(() => readBundle('/nowhere/drover-1.2.3-aarch64.apk')).toThrow(/not an app bundle/)
  })

  it('takes the bundle a version tag signs with the release key', () => {
    const directory = mkdtempSync(join(tmpdir(), 'drover-bundle-'))
    scratch.push(directory)
    const path = join(directory, 'Drover_1.2.3_arm64.aab')
    writeFileSync(path, 'bundle')
    expect(readBundle(path).toString()).toBe('bundle')
  })
})

describe('internal track', () => {
  it('takes the name the application has for it', () => {
    expect(trackName('internal', ['production', 'internal'])).toBe('internal')
    expect(trackName('internal', ['production', 'qa'])).toBe('qa')
    expect(trackName('internal', [])).toBe('internal')
    expect(trackName('alpha', ['qa'])).toBe('alpha')
  })
})

describe('Google identity', () => {
  const env = {
    PLAY_WORKLOAD_IDENTITY_PROVIDER: 'projects/1/locations/global/workloadIdentityPools/pool/providers/github',
    PLAY_SERVICE_ACCOUNT: 'publisher@project.example.test',
    ACTIONS_ID_TOKEN_REQUEST_URL: 'https://runner.example.test/token?api-version=2',
    ACTIONS_ID_TOKEN_REQUEST_TOKEN: 'runner'
  }

  it('exchanges the identity of the run for a token of the service account, with no stored key', async () => {
    const { calls, request } = recorder({
      'runner.example.test': { value: 'jwt' },
      'sts.googleapis.com': { access_token: 'federated' },
      'iamcredentials.googleapis.com': { accessToken: 'final' }
    })
    expect(await accessToken(env, request)).toBe('final')
    expect(calls[0].url).toBe(`${env.ACTIONS_ID_TOKEN_REQUEST_URL}&audience=${encodeURIComponent(`https://iam.googleapis.com/${env.PLAY_WORKLOAD_IDENTITY_PROVIDER}`)}`)
    expect(calls[1].json).toMatchObject({ audience: `//iam.googleapis.com/${env.PLAY_WORKLOAD_IDENTITY_PROVIDER}`, subjectToken: 'jwt' })
    expect(calls[2].url).toContain('publisher%40project.example.test:generateAccessToken')
    expect(calls[2].headers.authorization).toBe('Bearer federated')
    expect(calls[2].json.scope).toEqual(['https://www.googleapis.com/auth/androidpublisher'])
  })

  it('uses a token that is given, and stops without an identity', async () => {
    const { calls, request } = recorder()
    expect(await accessToken({ PLAY_ACCESS_TOKEN: 'given' }, request)).toBe('given')
    await expect(accessToken({ ...env, PLAY_SERVICE_ACCOUNT: '' }, request)).rejects.toThrow(/no Google identity/)
    expect(calls).toEqual([])
  })
})

describe('publication', () => {
  const answers = { '/edits/7/bundles': { versionCode: 9000 }, '/edits/7/tracks': { tracks: [{ track: 'internal' }] }, '/edits': { id: '7' } }

  it('validates and discards the edit unless asked to commit', async () => {
    const { calls, request } = recorder(answers)
    const result = await publish(order({ request }))
    expect(summary(calls)).toEqual([
      'POST /edits',
      'POST /upload/edits/7/bundles?uploadType=media',
      'GET /edits/7/tracks',
      'PUT /edits/7/tracks/internal',
      'POST /edits/7:validate',
      'DELETE /edits/7'
    ])
    expect(calls[3].json).toEqual({
      track: 'internal',
      releases: [{ versionCodes: ['9000'], status: 'draft', releaseNotes: [{ language: 'fr-FR', text: 'N' }] }]
    })
    expect(result.committed).toBe(false)
  })

  it('commits when asked, and sends the listing with it', async () => {
    const { calls, request } = recorder(answers)
    await publish(order({ request, bundle: null, withListing: true, commit: true }))
    expect(summary(calls)).toEqual([
      'POST /edits',
      'PUT /edits/7/listings/fr-FR',
      'PATCH /edits/7/details',
      'POST /edits/7:validate',
      'POST /edits/7:commit'
    ])
  })

  it('discards the edit when Google refuses a step', async () => {
    const { calls, request } = recorder({ ':validate': new Error('refused'), ...answers })
    await expect(publish(order({ request, commit: true }))).rejects.toThrow('refused')
    expect(summary(calls).slice(-2)).toEqual(['POST /edits/7:validate', 'DELETE /edits/7'])
  })

  it('refuses any track but the internal one before anything is sent', async () => {
    const { calls, request } = recorder(answers)
    await expect(publish(order({ request, track: 'production', commit: true }))).rejects.toThrow(/production refused/)
    await expect(publish(order({ request, track: 'qa' }))).rejects.toThrow(/refused/)
    expect(calls).toEqual([])
  })

  it('refuses a release status it does not know before anything is sent', async () => {
    const { calls, request } = recorder(answers)
    await expect(publish(order({ request, status: 'inProgress' }))).rejects.toThrow(/status/)
    expect(calls).toEqual([])
  })
})

describe('the Android package name', () => {
  it('is the application identifier with no hyphen, as the generated Android project has it', () => {
    const { identifier } = JSON.parse(readFileSync(join(import.meta.dirname, '..', '..', 'src-tauri', 'tauri.conf.json'), 'utf8'))
    expect(identifier).toBe('net.e-xode.drover')
    expect(androidPackage(identifier)).toBe('net.e_xode.drover')
    expect(androidPackage(identifier)).toMatch(/^[a-z][a-z0-9_]*(\.[a-z][a-z0-9_]*)+$/)
  })
})
