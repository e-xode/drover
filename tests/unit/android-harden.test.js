import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { activitySource, allowDictation, hardenManifest, isHardened, resizeForKeyboard, setTargetSdk } from '../../scripts/android-harden.mjs'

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

  it('asks for the microphone, leaves it optional and sees the speech and voice services, once', () => {
    const allowed = allowDictation(GENERATED)
    const count = (part) => allowed.split(part).length - 1
    expect(count('<uses-permission android:name="android.permission.RECORD_AUDIO" />')).toBe(1)
    expect(count('<uses-permission android:name="android.permission.MODIFY_AUDIO_SETTINGS" />')).toBe(1)
    expect(count('<uses-feature android:name="android.hardware.microphone" android:required="false" />')).toBe(1)
    expect(count('<queries><intent><action android:name="android.speech.RecognitionService" /></intent></queries>')).toBe(1)
    expect(count('<queries><intent><action android:name="android.intent.action.TTS_SERVICE" /></intent></queries>')).toBe(1)
    expect(count('<uses-permission')).toBe(3)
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
    expect(recording).toContain('if (silence) settle(free && !stopping && partial.isNotBlank()) else fail()')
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

  it('drops the words of a free sentence cut by an error or a pause, and stops a dictation with what it heard', () => {
    const recording = read('src-tauri/android/Recording.kt')
    expect(recording).toContain('if (begun && !free) stop() else cancel()')
    expect(recording).toContain('if (free && heardWords()) return settle(true)')
    expect(recording).toContain('clock.postDelayed({ stop() }, longestMs)')
    expect(recording).toContain('if (failed && free && cutShort()) return finish(Ending.FAILED, "")')
  })

  it('keeps the final words of a free sentence when the service fails between two sentences', () => {
    const recording = read('src-tauri/android/Recording.kt')
    expect(recording).toContain('private fun cutShort(): Boolean = unfinished || partial.isNotBlank() || said.isEmpty()')
    expect(recording).toMatch(/private fun keep\(text: String\) \{[^}]*unfinished = false/)
    expect(recording).toMatch(/if \(!segmented\) keep\(heard\)\s*unfinished = false/)
    expect(recording.split('unfinished = true')).toHaveLength(3)
  })

  it('ends a free sentence where nothing is recognised for a minute', () => {
    const recording = read('src-tauri/android/Recording.kt')
    expect(recording).toContain('private const val NOTHING_SAID_MS = 60_000L')
    expect(recording).toContain('if (free) clock.postDelayed({ if (!heardWords()) settle(false) }, NOTHING_SAID_MS)')
  })

  it('lasts the chosen time for a dictation, and five minutes in free listening', () => {
    const recording = read('src-tauri/android/Recording.kt')
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    expect(recording).toContain('private const val LONGEST_MS = 300_000L')
    expect(recording).toContain('private val longestMs: Long = LONGEST_MS')
    expect(plugin).toContain('var longest: Int = 300')
    expect(plugin).toContain('}, longestMs = asked.longest * 1_000L)')
    expect(plugin).toContain('soFar, done, free = true)')
  })

  it('does not count down on a speaker whose speech service gives no partial results', () => {
    const recording = read('src-tauri/android/Recording.kt')
    expect(recording).toMatch(/spoke = true\s*unfinished = true\s*begin\(\)\s*clock\.removeCallbacks\(quiet\)/)
    expect(recording).toContain('Runnable { if (spoke || said.isNotEmpty()) stop() else settle(false) }')
    expect(recording).toContain('if (current) awaitQuiet(if (partials) quietMs else NO_SPEECH_MS)')
  })

  it('ends a dictation after the chosen silence, only where partial results arrive', () => {
    const recording = read('src-tauri/android/Recording.kt')
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    expect(recording).toContain('if (over || stopping || !(free || partials)) return')
    expect(recording).toMatch(/val changed = text != partial\s*partials = true\s*if \(changed\) awaitQuiet\(\)\s*partial = text/)
    expect(plugin).toContain('var silence: Int = 6')
    expect(plugin).toContain('val silenceMs = asked.silence * 1_000')
    expect(plugin).toContain('listening(invoke, silenceMs), languagesFor(invoke), silenceMs.toLong(), ::judge, {')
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

  it('ends a sentence after the chosen quiet, without waiting for a first word', () => {
    const recording = read('src-tauri/android/Recording.kt')
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    expect(plugin).toContain('var silenceMs: Int = 1_500')
    expect(plugin).toContain('val silenceMs = asked.silenceMs')
    expect(plugin).toContain('silenceMs.toLong(), judged, started, soFar, done, free = true)')
    expect(read('src-tauri/src/lib.rs')).toMatch(/#\[serde\(rename_all = "camelCase"\)\]\s*struct ListeningAsked \{[^}]*silence_ms: u32,/)
    expect(plugin).toContain('val judged: (Ending) -> Unit = { if (it != Ending.NOTHING) judge(it) }')
    expect(recording).not.toContain('if (!free) awaitQuiet')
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
    expect(plugin).toMatch(/stopDriver\(\)\s*recording\?\.giveWay\(\)\s*microphoneWanted = true/)
  })

  it('wants no listening after a refusal, and stops a former driver before it starts another', () => {
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    expect(plugin).toMatch(/private fun refuseMicrophone\(invoke: Invoke\) \{\s*freeWanted = false\s*freeStreamWanted = false/)
    expect(plugin).toMatch(/free\?\.stop\(\)\s*var own: FreeListening\? = null/)
  })

  it('lets the stream of a free listening run past the longest recording', () => {
    const stream = read('src-tauri/android/MicrophoneStream.kt')
    expect(stream).toContain('if (!free) sent++')
    expect(read('src-tauri/android/DictationPlugin.kt')).toContain('}, asked.free, asked.cancelled)')
  })
})

describe('the voice of the phone', () => {
  const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8')

  it('is driven by a source copied with the others, which logs nothing', () => {
    expect(read('scripts/android-harden.mjs')).toContain("'Speaking.kt'")
    const speaking = read('src-tauri/android/Speaking.kt')
    expect(speaking).toContain('package net.e_xode.drover\n')
    expect(speaking).not.toMatch(/\bLog\.|println/)
  })

  it('answers the three commands, and releases the engine with the activity', () => {
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    for (const command of ['speak', 'stopSpeaking', 'speechAvailable']) {
      expect(plugin).toMatch(new RegExp(`@Command\\s*fun ${command}\\(invoke: Invoke\\)`))
    }
    expect(plugin).toMatch(/override fun onDestroy\(activity: AppCompatActivity\) \{[^}]*speaking\.release\(\)/)
    expect(read('src-tauri/android/Speaking.kt')).toContain('engine?.shutdown()')
  })

  it('stops speaking before the microphone opens, and when the application is left', () => {
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    for (const method of ['dictate', 'startRecording', 'startMicrophone', 'startFree']) {
      expect(plugin).toMatch(new RegExp(`fun ${method}\\(invoke: Invoke\\) \\{[^}]*speaking\\.hush\\(\\)`))
    }
    expect(plugin).toMatch(/override fun onPause\(activity: AppCompatActivity\) \{[^}]*speaking\.hush\(\)/)
  })

  it('prefers a voice of the phone, takes the audio focus and gives it back, and cuts a long text', () => {
    const speaking = read('src-tauri/android/Speaking.kt')
    expect(speaking).toContain('!it.isNetworkConnectionRequired')
    expect(speaking).toContain('audio.requestAudioFocus(request)')
    expect(speaking).toContain('audio.abandonAudioFocusRequest(it)')
    expect(speaking).toContain('TextToSpeech.getMaxSpeechInputLength()')
  })
})

describe('the microphone of the phone during a reading', () => {
  const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8')

  it('is asked to watch without cutting the voice or prompting for a permission', () => {
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    expect(plugin).toContain('var watch: Boolean = false')
    expect(plugin).toContain('var cancelled: Boolean = false')
    expect(plugin).toContain('if (!asked.watch) speaking.hush()')
    expect(plugin).toContain('freeStreamWanted = asked.free && !asked.watch')
    expect(plugin).toMatch(/PermissionState\.GRANTED -> stream\(invoke\)\s*asked\.watch -> invoke\.reject\([^)]*"denied"\)/)
    expect(plugin).toContain('if (unopened && asked.free && !asked.watch) freeOn = false')
  })

  it('cancels the echo on the speakers, fails where it cannot, and frees the canceller', () => {
    const stream = read('src-tauri/android/MicrophoneStream.kt')
    expect(stream).toContain('if (cancelled) MediaRecorder.AudioSource.VOICE_COMMUNICATION else MediaRecorder.AudioSource.VOICE_RECOGNITION')
    expect(stream).toContain('AcousticEchoCanceler.create(microphone.audioSessionId) ?: return false')
    expect(stream).toMatch(/setEnabled\(true\)\s*made\.getEnabled\(\)/)
    expect(stream).toContain('if (next != null && cancelling(next) && records(next)) return next')
    expect(stream).toMatch(/private fun close\(microphone: AudioRecord\) \{[^}]*\}[^}]*\}\s*canceller\?\.release\(\)/)
    expect(stream).not.toMatch(/\bLog\.|println/)
  })

  it('tells the output it reads aloud on, and changes the audio mode in one place', () => {
    const speaking = read('src-tauri/android/Speaking.kt')
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    expect(speaking).toContain('audio.getAudioDevicesForAttributes(media)')
    expect(speaking).toContain('audio.getDevices(AudioManager.GET_DEVICES_OUTPUTS)')
    expect(speaking).toContain('AcousticEchoCanceler.isAvailable()')
    for (const type of ['WIRED_HEADSET', 'WIRED_HEADPHONES', 'USB_HEADSET', 'BLE_HEADSET']) {
      expect(speaking).toContain(`AudioDeviceInfo.TYPE_${type}`)
    }
    expect(speaking).not.toMatch(/HEADSETS = setOf\([^)]*A2DP/s)
    expect(plugin).toMatch(/@Command\s*fun voiceOutput\(invoke: Invoke\)/)
    for (const key of ['kind', 'cancels', 'name']) {
      expect(plugin).toContain(`put("${key}", output.${key})`)
    }
    for (const source of [speaking, plugin, read('src-tauri/android/MicrophoneStream.kt')]) {
      expect(source).not.toMatch(/setMode\(|audio\.mode|isSpeakerphoneOn|setCommunicationDevice/)
    }
  })
})

describe('the call audio of the phone during a watched reading on its speaker', () => {
  const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8')
  const call = read('src-tauri/android/CommunicationAudio.kt')
  const speaking = read('src-tauri/android/Speaking.kt')
  const plugin = read('src-tauri/android/DictationPlugin.kt')
  const body = (source, declared) => source.slice(source.indexOf(declared)).split(/\n {2}\}\n/)[0]

  it('is a source copied with the others, which logs nothing, and one permission the build expects', () => {
    expect(read('scripts/android-harden.mjs')).toContain("'CommunicationAudio.kt'")
    expect(call).toContain('package net.e_xode.drover\n')
    expect(call).not.toMatch(/\bLog\.|println/)
    expect(read('scripts/build-android.sh')).toContain(
      'EXPECTED_PERMISSIONS="android.permission.INTERNET\nandroid.permission.MODIFY_AUDIO_SETTINGS\nandroid.permission.RECORD_AUDIO\nandroid.permission.USE_BIOMETRIC\n'
    )
  })

  it('selects the speaker, never over a call, and gives back all it changed, once', () => {
    const enter = body(call, 'fun enter()')
    const leave = body(call, 'fun leave()')
    expect(enter).toContain('if (held || taken()) return')
    expect(enter).toContain('audio.mode = AudioManager.MODE_IN_COMMUNICATION')
    expect(enter).toMatch(/if \(!selectSpeaker\(\)\) \{\s*audio\.mode = AudioManager\.MODE_NORMAL\s*return/)
    expect(leave).toContain('if (!held) return')
    expect(leave).toContain('audio.unregisterAudioDeviceCallback(plugged)')
    expect(leave).toContain('releaseSpeaker()')
    expect(leave).toContain('audio.mode = AudioManager.MODE_NORMAL')
    expect(call).toContain('audio.setCommunicationDevice(speaker)')
    expect(call).toContain('audio.clearCommunicationDevice()')
    expect(call).toContain('audio.isSpeakerphoneOn = speakerphoneWas')
    expect(call).toMatch(/onAudioDevicesAdded[\s\S]{0,120}if \(addedDevices\.any \{[^}]*\}\) leave\(\)/)
  })

  it('is entered only for a watched microphone with echo cancellation, on the speaker of the phone, before it opens', () => {
    const stream = body(plugin, 'private fun stream(')
    expect(stream).toContain('val onSpeakers = asked.watch && asked.cancelled')
    expect(stream).toContain('if (onSpeakers && speaking.onOwnSpeaker()) callAudio.enter() else callAudio.leave()')
    expect(plugin.split('callAudio.enter()')).toHaveLength(2)
    expect(stream.indexOf('callAudio.enter()')).toBeLessThan(stream.indexOf('next.start()'))
    expect(speaking).toContain('AudioDeviceInfo.TYPE_BUILTIN_SPEAKER in types && types.all { it in PARTS_OF_THE_PHONE }')
  })

  it('is left on every way out of a reading', () => {
    expect(body(plugin, 'override fun onPause(')).toContain('callAudio.leave()')
    expect(body(plugin, 'override fun onDestroy(')).toContain('callAudio.leave()')
    expect(body(plugin, 'private fun stopStream(')).toContain('if (watched != null) watchOver()')
    expect(body(plugin, 'private fun watchOver()')).toContain('if (!speaking.sounding) callAudio.leave()')
    expect(body(plugin, 'private fun voiceOver(')).toContain('if (readingOver || watched == null) callAudio.leave()')
    expect(plugin).toContain('if (own != null && watched === own) watchOver()')
    expect(body(speaking, 'fun hush()')).toMatch(/silence\(\)\s*over\(true\)/)
    expect(body(speaking, 'private fun finish(')).toContain('if (settle(current, outcome)) over(true)')
    expect(body(speaking, 'private fun finishSound(')).toContain('if (settleSound(current, outcome)) over(false)')
  })

  it('is kept when one reading replaces another', () => {
    for (const declared of ['fun speak(', 'fun play(']) {
      expect(body(speaking, declared)).toContain('silence()')
      expect(body(speaking, declared)).not.toContain('hush()')
    }
    expect(body(speaking, 'private fun silence()')).not.toContain('over(')
  })

  it('plays the sound of the server from memory, as call audio only while it is held', () => {
    expect(speaking).toContain('private fun attributes(): AudioAttributes = if (call.held) conversation else media')
    expect(speaking).toContain('spoken(AudioAttributes.USAGE_VOICE_COMMUNICATION)')
    expect(speaking).toContain('private class HeldSound(private val bytes: ByteArray) : MediaDataSource()')
    expect(speaking).toContain('player.setDataSource(HeldSound(sound))')
    expect(speaking).toContain('speaker.setAudioAttributes(attributes())')
    for (const source of [speaking, plugin]) {
      expect(source).not.toMatch(/FileOutputStream|createTempFile|writeBytes|cacheDir|openFileOutput/)
    }
    expect(plugin).toMatch(/@Command\s*fun playSound\(invoke: Invoke\)/)
  })

  it('says once that the voice began, only to a watch on speakers', () => {
    expect(plugin).toContain('voiceAwaited = if (onSpeakers) live else null')
    expect(plugin).toMatch(/voiceAwaited\?\.let \{ tellEvent\(it, "voiced"\) \}\s*voiceAwaited = null/)
    expect(speaking).toContain('if (current.at == 0) began()')
    expect(body(speaking, 'private fun start(')).toMatch(/current\.player\.start\(\)[\s\S]*began\(\)/)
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

describe('the keyword detector of earlier versions', () => {
  const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8')

  it('is neither built nor packaged any more, and its unpacked model is erased on a phone', () => {
    for (const path of ['scripts/android-harden.mjs', 'scripts/build-android.sh', 'src-tauri/tauri.linux.conf.json', '.github/workflows/installers.yml', 'package.json', 'crates/drover-voice/Cargo.toml']) {
      expect([path, /vosk|keyword|fetch-voice|build:desktop/i.test(read(path))]).toEqual([path, false])
    }
    const plugin = read('src-tauri/android/DictationPlugin.kt')
    expect(plugin).toContain('listOf("vosk-model-small-fr-0.22", "vosk-model-small-fr-0.22.part")')
    expect(plugin).toMatch(/override fun load\(webView: WebView\) \{[^}]*noBackupFilesDir/)
    expect(plugin).toContain('deleteRecursively()')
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
    expect(plugin).toMatch(/fun startFree\(invoke: Invoke\) \{\s*stopStream\("stopped"\)/)
    expect(plugin).toContain('microphoneWanted -> stream(invoke)')
    expect(plugin).toContain('if (recording != null || microphone != null || freeOn)')
  })
})
