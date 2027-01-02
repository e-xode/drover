import { afterEach, describe, expect, it, vi } from 'vitest'
import { reactive } from 'vue'
import { createDemoBackend } from '../../src/backend/demo'
import { createMockBackend } from '../../src/backend/mock'
import { createTauriBackend } from '../../src/backend/tauri'
import en from '../../src/i18n/en.json'
import fr from '../../src/i18n/fr.json'
import { i18n, wordFor } from '../../src/i18n'
import { readHidden } from '../../src/shared/hidden'
import { DEFAULT_NOTICES } from '../../src/shared/notices'
import { createFleetActions } from '../../src/stores/fleet'

const invoke = vi.hoisted(() => vi.fn(async () => ({})))
vi.mock('@tauri-apps/api/core', () => ({ invoke, Channel: class {} }))

const OF_ANOTHER_SYSTEM = { en: /android|\bphone|fingerprint|screen lock/i, fr: /android|téléphone|empreinte|(?<!dé)verrouillage/i }
const ABOUT_KEYS = /^(key\.|settings\.deviceKey\.|errors\.key|errors\.password|privacy\.(device|permissions|deletion))/

function texts(node, prefix = '') {
  return Object.entries(node).flatMap(([name, value]) => (typeof value === 'object' ? texts(value, `${prefix}${name}.`) : [[`${prefix}${name}`, value]]))
}

function setup(search) {
  const state = reactive({ key: { state: 'missing' }, machines: [], sessions: {}, status: {}, engine: {}, windows: {}, activeTab: {}, seen: {}, hidden: readHidden(), peeked: [], quiet: [], noticeSettings: DEFAULT_NOTICES, notices: [], resumes: 0, leftAt: 0 })
  return { state, actions: createFleetActions(createMockBackend(search), state) }
}

function shown(key, locale = 'en') {
  return i18n.global.t(key, {}, { locale })
}

describe.each([
  ['en', en],
  ['fr', fr]
])('the iPhone texts in %s', (locale, { ios, ...base }) => {
  const usual = Object.fromEntries(texts(base))
  const variants = Object.fromEntries(texts(ios))
  const named = (key) => OF_ANOTHER_SYSTEM[locale].test(usual[key])

  it('has a variant for every text about keys and passwords that names Android, a phone or a fingerprint', () => {
    expect(Object.keys(usual).filter((key) => ABOUT_KEYS.test(key) && named(key) && !variants[key])).toEqual([])
  })

  it('names none of them, and only replaces texts that exist', () => {
    expect(Object.keys(variants).filter((key) => OF_ANOTHER_SYSTEM[locale].test(variants[key]))).toEqual([])
    expect(Object.keys(variants).filter((key) => usual[key] === undefined)).toEqual([])
  })
})

describe('the system the application runs on', () => {
  afterEach(() => {
    wordFor('desktop')
    invoke.mockClear()
  })

  it('is given by the preview with the state of the key', async () => {
    const status = (search) => createMockBackend(search).keyStatus()
    expect((await status('')).system).toBe('desktop')
    expect((await status('phone=lock')).system).toBe('android')
    expect(await status('phone=lock&system=ios')).toMatchObject({ system: 'ios', canImport: false })
  })

  it('chooses the words of an iPhone once the key is read, and leaves the others as they are', async () => {
    await setup('phone=lock&system=android').actions.refreshKey()
    expect(shown('key.lockedIntro')).toBe(en.key.lockedIntro)

    await setup('phone=lock&system=ios').actions.refreshKey()
    expect(shown('key.lockedIntro')).toBe(en.ios.key.lockedIntro)
    expect(shown('errors.keys_erased', 'fr')).toBe(fr.ios.errors.keys_erased)
    expect(shown('key.unlock')).toBe(en.key.unlock)
    expect(shown('settings.deviceKey.kept')).toBe(en.settings.deviceKey.kept)

    await setup('').actions.refreshKey()
    expect(shown('key.lockedIntro')).toBe(en.key.lockedIntro)
    expect(shown('privacy.device', 'fr')).toBe(fr.privacy.device)
  })

  it('names Face ID on the approval it asks an iPhone for', async () => {
    wordFor('ios')
    await createTauriBackend().keyUnlock(null)
    expect(invoke).toHaveBeenCalledWith('key_unlock', { passphrase: null, approval: { title: en.key.approveOpen, subtitle: 'Face ID, Touch ID or passcode' } })
  })

  it('stays the one of the device in the demonstration', async () => {
    const demo = createDemoBackend({ language: 'en', system: 'ios' }, {}, { transcriber: 'off', choices: ['off', 'server'] })
    expect((await demo.keyStatus()).system).toBe('ios')
    expect((await demo.settingsGet()).system).toBeUndefined()
  })
})
