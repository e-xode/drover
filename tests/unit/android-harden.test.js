import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { activitySource, allowDictation, hardenManifest, isHardened, resizeForKeyboard, setTargetSdk, withDetector } from '../../scripts/android-harden.mjs'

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

  it('asks for the microphone, leaves it optional and sees the speech service, once', () => {
    const allowed = allowDictation(GENERATED)
    const count = (part) => allowed.split(part).length - 1
    expect(count('<uses-permission android:name="android.permission.RECORD_AUDIO" />')).toBe(1)
    expect(count('<uses-feature android:name="android.hardware.microphone" android:required="false" />')).toBe(1)
    expect(count('<queries><intent><action android:name="android.speech.RecognitionService" /></intent></queries>')).toBe(1)
    expect(count('<uses-permission')).toBe(2)
    expect(allowed.indexOf('RECORD_AUDIO')).toBeLessThan(allowed.indexOf('<application'))
    expect(allowDictation(allowed)).toBe(allowed)
    expect(() => allowDictation('<application />')).toThrow()
  })

  it('ends a recording even when the recogniser cannot be freed, and on an empty result', () => {
    const recording = read('src-tauri/android/Recording.kt')
    expect(recording).toMatch(/try \{\s*recognizer\.destroy\(\)\s*\} catch \(e: IllegalArgumentException\) \{\s*\}/)
    expect(recording).toMatch(/release\(\)\s*said\.clear\(\)\s*partial = ""\s*ended\(ending, text\)/)
    expect(recording).toContain('if (stopping || heard.isBlank()) settle(false) else listen()')
  })

  it('settles one recording with its words before the next, and leaves no call unanswered', () => {
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    expect(read('src-tauri/android/Recording.kt')).toContain('if (begun) settle(false) else cancel()')
    expect(plugin).toContain('recording?.giveWay()')
    expect(plugin).toMatch(/waiting\?\.resolve\(JSObject\(\)\)\s*waiting = invoke/)
  })

  it('asks which language is spoken only from Android 14, with no language chosen', () => {
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    const recording = read('src-tauri/android/Recording.kt')
    expect(plugin).toContain('if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE || tag(asked) != null) return emptyList()')
    expect(recording).toContain('if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE || languages.isEmpty()) return this')
    expect(recording).toContain('RecognizerIntent.LANGUAGE_SWITCH_HIGH_PRECISION')
    expect(recording).not.toContain('triggerModelDownload')
    expect(plugin).not.toContain('triggerModelDownload')
  })

  it('falls back to the plain request before a detecting recording is reported failed', () => {
    const recording = read('src-tauri/android/Recording.kt')
    expect(recording).toContain('if (!fallBack()) settle(true)')
    expect(recording).toContain('clock.postDelayed({ fail() }, ANSWER_WAIT_MS)')
    expect(recording).toMatch(/catch \(e: SecurityException\) \{\s*fail\(\)\s*\}/)
    expect(recording).toContain('if (silence) settle(handsFree && !stopping && partial.isNotBlank()) else fail()')
    expect(recording).toMatch(/private fun fallBack\(\): Boolean \{\s*if \(languages\.isEmpty\(\) \|\| stopping \|\| over\) return false\s*languages = emptyList\(\)[^}]*renew\(\)\s*listenAnew\(\)/)
  })

  it('gives each recogniser a listener that is deaf once it has been replaced', () => {
    const recording = read('src-tauri/android/Recording.kt')
    const ears = recording.slice(recording.indexOf('private inner class Ears('))
    const callbacks = ears.split('override fun ').slice(1)
    expect(recording).toContain('get() = !over && of === recognizer')
    expect(recording).toContain('next.setRecognitionListener(Ears(next))')
    expect(recording.split('setRecognitionListener(')).toHaveLength(2)
    expect(recording.split('createSpeechRecognizer(context)')).toHaveLength(recording.split('heardBy(SpeechRecognizer.').length)
    expect(callbacks).toHaveLength(11)
    for (const callback of callbacks) {
      expect(callback).toMatch(/^on\w+\([^)]*\) (\{\}|\{\s*if \((!current\) return|current\) ))/)
    }
  })

  it('stops detecting until restart on a failure, or on two silent attempts in a row', () => {
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    expect(plugin).toMatch(/^private var detectionFailed = false$/m)
    expect(plugin.split('detectionFailed = false')).toHaveLength(2)
    expect(plugin).toContain('private const val SILENT_ATTEMPTS = 2')
    expect(plugin).toContain('Ending.HEARD -> silentInARow = 0')
    expect(plugin).toContain('Ending.NOTHING -> if (++silentInARow >= SILENT_ATTEMPTS) detectionFailed = true')
    expect(plugin).toContain('Ending.FAILED -> detectionFailed = true')
    expect(plugin).toContain('if (detectionFailed) emptyList() else spokenLanguages(')
    expect(plugin).toContain('if (windowDetects) judge(ending)')
    expect(plugin).toContain('Activity.RESULT_CANCELED -> invoke.resolve(JSObject())')
  })

  it('does not hold a recording the user interrupted against detection', () => {
    const recording = read('src-tauri/android/Recording.kt')
    expect(read('src-tauri/android/DictationPlugin.kt')).toContain('recording?.leave()')
    expect(recording).toContain('if (languages.isNotEmpty() && tellsAboutDetection(ending)) judged(ending)')
    expect(recording).toContain('val interrupted = left || (stopping && !spoke)')
    expect(recording).toContain('Ending.NOTHING -> begun && !interrupted')
    expect(recording).toContain('Ending.FAILED -> !interrupted')
    expect(recording).toContain('Ending.DROPPED -> false')
  })

  it('records from a source copied with it, frees the recogniser and logs nothing', () => {
    const recording = read('src-tauri/android/Recording.kt')
    expect(recording).toContain('package net.e_xode.drover\n')
    expect(recording).toContain('recognizer.destroy()')
    for (const source of [recording, read('src-tauri/android/DictationPlugin.kt')]) {
      expect(source).not.toMatch(/\bLog\.|println/)
    }
  })

  it('drops the words of a hands-free recording cut by an error, a timeout or a pause', () => {
    const recording = read('src-tauri/android/Recording.kt')
    expect(recording).toContain('private val handsFree = quietMs > 0L')
    expect(recording).toContain('if (begun && !handsFree) stop() else cancel()')
    expect(recording).toContain('if (handsFree && heardWords()) return settle(true)')
    expect(recording).toContain('clock.postDelayed({ if (handsFree && !free) finish(Ending.FAILED, "") else stop() }, LONGEST_MS)')
    expect(recording).toContain('if (failed && handsFree && cutShort()) return finish(Ending.FAILED, "")')
  })

  it('keeps the final words of a hands-free recording when the service fails between two sentences', () => {
    const recording = read('src-tauri/android/Recording.kt')
    expect(recording).toContain('private fun cutShort(): Boolean = unfinished || partial.isNotBlank() || said.isEmpty()')
    expect(recording).toMatch(/private fun keep\(text: String\) \{[^}]*unfinished = false/)
    expect(recording).toMatch(/if \(!segmented\) keep\(heard\)\s*unfinished = false/)
    expect(recording.split('unfinished = true')).toHaveLength(3)
  })

  it('ends a hands-free recording where nothing is recognised for a minute', () => {
    const recording = read('src-tauri/android/Recording.kt')
    expect(recording).toContain('private const val NOTHING_SAID_MS = 60_000L')
    expect(recording).toContain('if (handsFree) clock.postDelayed({ if (!heardWords()) settle(false) }, NOTHING_SAID_MS)')
  })

  it('does not count down on a speaker whose speech service gives no partial results', () => {
    const recording = read('src-tauri/android/Recording.kt')
    expect(recording).toMatch(/spoke = true\s*unfinished = true\s*begin\(\)\s*clock\.removeCallbacks\(quiet\)/)
    expect(recording).toContain('Runnable { if (spoke || said.isNotEmpty()) stop() else settle(false) }')
    expect(recording).toContain('if (current) awaitQuiet(if (partials) quietMs else NO_SPEECH_MS)')
  })

  it('ends a hands-free recording after a quiet moment only', () => {
    const recording = read('src-tauri/android/Recording.kt')
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    expect(recording).toContain('if (quietMs == 0L || over || stopping) return')
    expect(recording).toContain('if (text != partial) awaitQuiet()')
    expect(plugin).toContain('private const val HANDS_FREE_SILENCE_MS = 3_000')
    expect(plugin).toContain('val quiet = if (asked.handsFree) HANDS_FREE_SILENCE_MS else 0')
    expect(plugin).toContain('if (!asked.handsFree || it != Ending.NOTHING) judge(it)')
  })
})

describe('free listening on the phone', () => {
  const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8')

  it('is driven by a source copied with the others, which logs nothing', () => {
    expect(read('scripts/android-harden.mjs')).toContain("'FreeListening.kt'")
    const driver = read('src-tauri/android/FreeListening.kt')
    expect(driver).toContain('package net.e_xode.drover\n')
    expect(driver).not.toMatch(/\bLog\.|println/)
  })

  it('ends a sentence after two seconds of quiet, without waiting for a first word', () => {
    const recording = read('src-tauri/android/Recording.kt')
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    expect(plugin).toContain('private const val FREE_SILENCE_MS = 2_000')
    expect(plugin).toContain('FREE_SILENCE_MS.toLong(), judged, started, soFar, done, free = true)')
    expect(plugin).toContain('val judged: (Ending) -> Unit = { if (it != Ending.NOTHING) judge(it) }')
    expect(recording).toContain('if (!free) awaitQuiet(NO_SPEECH_MS)')
  })

  it('starts the recogniser again as the table says', () => {
    const driver = read('src-tauri/android/FreeListening.kt')
    for (const constant of [
      'SHORT_NOTHING_MS = 1_000L',
      'SHORT_NOTHING_PAUSE_MS = 250L',
      'MOST_SHORT_NOTHINGS = 20',
      'FAILED_PAUSE_MS = 1_000L',
      'MOST_FAILURES = 2',
      'FAILURE = "dictation_failed"'
    ]) {
      expect(driver).toContain(`private const val ${constant}`)
    }
    expect(driver).toMatch(/Ending\.HEARD -> \{\s*failures = 0\s*shortNothings = 0\s*tell\("sentence", text\)\s*again\(0L\)/)
    expect(driver).toMatch(/if \(lasted >= SHORT_NOTHING_MS\) \{[^}]*again\(0L\)\s*\} else if \(\+\+shortNothings >= MOST_SHORT_NOTHINGS\) \{\s*failed\(\)\s*\} else \{\s*again\(SHORT_NOTHING_PAUSE_MS\)/)
    expect(driver).toMatch(/if \(\+\+failures >= MOST_FAILURES\) \{\s*end\(FAILURE\)\s*\} else \{\s*tell\("failed", FAILURE\)\s*again\(FAILED_PAUSE_MS\)/)
    expect(driver).toContain('Ending.DROPPED -> {}')
  })

  it('keeps the screen on through its pauses, until it is over or the application is left', () => {
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    expect(plugin).toMatch(/if \(done\) \{\s*freeOn = false/)
    expect(plugin).toMatch(/override fun onPause\(activity: AppCompatActivity\) \{\s*freeOn = false\s*free\?\.leave\(\)/)
    expect(plugin).toMatch(/override fun onDestroy\(activity: AppCompatActivity\) \{\s*freeOn = false\s*free\?\.leave\(\)/)
  })

  it('gives the microphone up to every other use of it', () => {
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    for (const command of ['startRecording', 'startMicrophone', 'startFree']) {
      expect(plugin).toMatch(new RegExp(`fun ${command}\\(invoke: Invoke\\) \\{\\s*stopStream\\("stopped"\\)\\s*stopDriver\\(\\)`))
    }
    expect(plugin).toMatch(/stopStream\("stopped"\)\s*stopDriver\(\)\s*watcher\?\.stop\("stopped"\)\s*var answered/)
  })

  it('wants no listening after a refusal, and stops a former driver before it starts another', () => {
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    expect(plugin).toMatch(/private fun refuseMicrophone\(invoke: Invoke\) \{\s*freeWanted = false\s*freeStreamWanted = false/)
    expect(plugin).toMatch(/free\?\.stop\(\)\s*var own: FreeListening\? = null/)
  })

  it('lets the stream of a free listening run past the longest recording', () => {
    const stream = read('src-tauri/android/MicrophoneStream.kt')
    expect(stream).toContain('if (!free) sent++')
    expect(read('src-tauri/android/DictationPlugin.kt')).toContain('}, asked.free)')
  })
})

describe('the clipboard plugin', () => {
  const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8')

  it('is copied into the project and declared where the application looks for it', () => {
    expect(read('scripts/android-harden.mjs')).toContain("'ClipboardPlugin.kt'")
    const plugin = read('src-tauri/android/ClipboardPlugin.kt')
    expect(plugin).toContain('package net.e_xode.drover\n')
    expect(plugin).toContain('class ClipboardPlugin(')
    expect(read('src-tauri/src/lib.rs')).toContain('register_android_plugin(ANDROID_PACKAGE, "ClipboardPlugin")')
  })

  it('reads the text only, never what another application would open, and logs nothing', () => {
    const plugin = read('src-tauri/android/ClipboardPlugin.kt')
    expect(plugin).not.toContain('coerceToText')
    expect(plugin).not.toMatch(/\bLog\.|println/)
  })
})

describe('the keyword detector', () => {
  const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8')
  const SOURCES = ['KeywordJudge.kt', 'KeywordModel.kt', 'KeywordWatcher.kt', 'MicrophoneStream.kt']
  const GRADLE = 'android {}\n\ndependencies {\n    implementation("androidx.webkit:webkit:1.14.0")\n}\n'

  it('adds its two libraries to the dependencies, once', () => {
    const added = withDetector(GRADLE)
    expect(added).toContain('dependencies {\n    implementation(files("libs/vosk-android.aar", "libs/jna.aar"))\n')
    expect(added).toContain('implementation("androidx.webkit:webkit:1.14.0")')
    expect(withDetector(added)).toBe(added)
    expect(() => withDetector('android {}')).toThrow()
  })

  it('is copied into the project with every source, logs nothing and keeps its classes when shrunk', () => {
    const harden = read('scripts/android-harden.mjs')
    for (const source of SOURCES) {
      expect(harden).toContain(`'${source}'`)
      expect(read(`src-tauri/android/${source}`)).toContain('package net.e_xode.drover\n')
      expect(read(`src-tauri/android/${source}`)).not.toMatch(/\bLog\.|println/)
    }
    const rules = read('src-tauri/android/keyword.pro')
    expect(rules).toContain('-keep class com.sun.jna.** { *; }')
    expect(rules).toContain('-keep class org.vosk.** { *; }')
  })

  it('frees the microphone before it says the keyword was heard, and never leaves the folder', () => {
    const watcher = read('src-tauri/android/KeywordWatcher.kt')
    expect(watcher).toMatch(/hear\(microphone, ears, judge\)\s*\} finally \{\s*close\(microphone\)/)
    expect(watcher).toContain('microphone.release()')
    expect(read('src-tauri/android/KeywordModel.kt')).toContain('if (!target.canonicalPath.startsWith(part.canonicalPath + File.separator)) throw')
  })

  it('gives the detector close-sounding words to fall on, and waits for a steady keyword', () => {
    const judge = read('src-tauri/android/KeywordJudge.kt')
    expect(judge).toContain('"ok majordome" to Rules("major ')
    expect(judge).toContain('"ok capitaine" to Rules("capitale ')
    expect(judge).toContain('requireNotNull(KEYWORDS[phrase])')
    expect(judge).toContain('steady >= rules.steadyReads')
    expect(judge).toContain('(listOf(phrase) + wanted + decoys() + "[unk]").distinct()')
  })

  it('takes a single word alone, never at the end of a sentence', () => {
    const judge = read('src-tauri/android/KeywordJudge.kt')
    expect(judge).toContain('"majordome" to Rules(')
    expect(judge).toContain('if (wanted.size == 1 && heard.size != 1) emptyList() else heard.takeLast(wanted.size)')
    expect(judge.match(/endOf\(/g)).toHaveLength(3)
  })

  it('downloads each of its files against a pinned digest', () => {
    const fetch = read('scripts/fetch-keyword.sh')
    expect(fetch.match(/^fetch \S+ [0-9a-f]{64}/gm)).toHaveLength(3)
  })
})

describe('the microphone of the phone for the service of the user', () => {
  const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8')

  it('sends 100 ms blocks of 16 kHz mono and frees the microphone however it ends', () => {
    const stream = read('src-tauri/android/MicrophoneStream.kt')
    expect(stream).toContain('private const val RATE = 16_000')
    expect(stream).toContain('private const val READ = RATE / 10')
    expect(stream).toContain('ByteOrder.LITTLE_ENDIAN')
    expect(stream).toContain('Base64.NO_WRAP')
    expect(stream).toContain('while (sent < MOST_BLOCKS)')
    expect(stream).toMatch(/send\(microphone\)\s*\} finally \{\s*close\(microphone\)/)
    expect(stream).toContain('microphone.release()')
  })

  it('is stopped when the application is left, and by every other use of the microphone', () => {
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    expect(plugin).toContain('microphone?.stop("left")')
    expect(plugin).toMatch(/fun startRecording\(invoke: Invoke\) \{\s*stopStream\("stopped"\)/)
    expect(plugin).toMatch(/private fun watchFor\(invoke: Invoke\) \{\s*val asked[^\n]*\s*stopStream\("stopped"\)/)
    expect(plugin).toContain('microphoneWanted -> stream(invoke)')
    expect(plugin).toContain('if (recording != null || watcher != null || microphone != null || freeOn)')
  })
})
