import { describe, expect, it } from 'vitest'
import { hardenManifest, isHardened, setTargetSdk } from '../../scripts/android-harden.mjs'

const GENERATED = `<?xml version="1.0" encoding="utf-8"?>
<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <uses-permission android:name="android.permission.INTERNET" />
    <application
        android:icon="@mipmap/ic_launcher"
        android:label="@string/app_name"
        android:theme="@style/Theme.drover"
        android:usesCleartextTraffic="\${usesCleartextTraffic}">
        <activity android:name=".MainActivity" android:exported="true" />
    </application>
</manifest>`

describe('Android manifest hardening', () => {
  it('disables system backup and device transfer', () => {
    const hardened = hardenManifest(GENERATED)
    expect(isHardened(GENERATED)).toBe(false)
    expect(isHardened(hardened)).toBe(true)
    expect(hardened).toContain('android:allowBackup="false"')
    expect(hardened).toContain('android:dataExtractionRules="@xml/data_extraction_rules"')
    expect(hardened).toContain('android:icon="@mipmap/ic_launcher"')
    expect(hardened).toContain('<activity android:name=".MainActivity"')
  })

  it('overrides a manifest that allows backup and stays stable when run twice', () => {
    const permissive = GENERATED.replace('<application', '<application android:allowBackup="true"')
    const once = hardenManifest(permissive)
    expect(once).not.toContain('android:allowBackup="true"')
    expect(isHardened(once)).toBe(true)
    expect(hardenManifest(once)).toBe(once)
  })

  it('refuses a manifest without an application element', () => {
    expect(() => hardenManifest('<manifest></manifest>')).toThrow()
  })
})

describe('Android target API level', () => {
  const GRADLE = 'android {\n    compileSdk = 37\n    defaultConfig {\n        minSdk = 24\n        targetSdk = 37\n    }\n}'

  it('replaces the level the template targets and leaves the rest', () => {
    const lowered = setTargetSdk(GRADLE, '36')
    expect(lowered).toContain('targetSdk = 36')
    expect(lowered).toContain('compileSdk = 37')
    expect(lowered).toContain('minSdk = 24')
    expect(setTargetSdk(lowered, 36)).toBe(lowered)
  })

  it('refuses a build file without a target, and a level that is not a number', () => {
    expect(() => setTargetSdk('android {}', 36)).toThrow()
    expect(() => setTargetSdk(GRADLE, undefined)).toThrow()
    expect(() => setTargetSdk(GRADLE, '36; evil')).toThrow()
  })
})
