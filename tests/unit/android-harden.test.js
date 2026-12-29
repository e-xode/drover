import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { activitySource, hardenManifest, isHardened, resizeForKeyboard, setTargetSdk } from '../../scripts/android-harden.mjs'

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

describe('the application above the on-screen keyboard', () => {
  const template = `package net.e_xode.drover

import android.os.Bundle
import androidx.activity.enableEdgeToEdge

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    enableEdgeToEdge()
    super.onCreate(savedInstanceState)
  }
}
`
  const ours = `package net.e_xode.drover

class MainActivity : TauriActivity() {
  private fun keepAboveKeyboard(content: View) {}
}
`

  it('asks the system to resize the activity, once', () => {
    const resized = resizeForKeyboard(GENERATED)
    expect(resized).toContain('android:windowSoftInputMode="adjustResize" android:name=".MainActivity"')
    expect(resizeForKeyboard(resized)).toBe(resized)
    expect(resizeForKeyboard(resized.replace('adjustResize', 'adjustPan'))).toBe(resized)
    expect(() => resizeForKeyboard(GENERATED.replace('.MainActivity', '.Other'))).toThrow()
  })

  it('replaces the generated activity, keeps its package and refuses an unknown one', () => {
    const replaced = activitySource(template.replace('net.e_xode.drover', 'net.example.test'), ours)
    expect(replaced).toContain('package net.example.test')
    expect(replaced).toContain('keepAboveKeyboard')
    expect(activitySource(replaced, ours)).toBe(replaced)
    expect(() => activitySource(template.replace('}\n}', '}\n  override fun onStop() {}\n}'), ours)).toThrow()
    expect(() => activitySource('class Other', ours)).toThrow()
  })
})

describe('the dictation plugin', () => {
  const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8')

  it('is declared where the application looks for it', () => {
    const identifier = JSON.parse(read('src-tauri/tauri.conf.json')).identifier.replace(/-/g, '_')
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    expect(plugin).toContain(`package ${identifier}\n`)
    expect(plugin).toContain('class DictationPlugin(')
    expect(read('src-tauri/src/lib.rs')).toContain(`const ANDROID_PACKAGE: &str = "${identifier}";`)
  })
})
