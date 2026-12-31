import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const BACKUP_ATTRIBUTES = {
  'android:allowBackup': 'false',
  'android:fullBackupContent': 'false',
  'android:dataExtractionRules': '@xml/data_extraction_rules'
}

const DICTATION_ENTRIES = [
  {
    present: /<uses-permission\b[^>]*android:name="android\.permission\.RECORD_AUDIO"/,
    entry: '<uses-permission android:name="android.permission.RECORD_AUDIO" />'
  },
  {
    present: /<uses-feature\b[^>]*android:name="android\.hardware\.microphone"/,
    entry: '<uses-feature android:name="android.hardware.microphone" android:required="false" />'
  },
  {
    present: /android:name="android\.speech\.RecognitionService"/,
    entry: '<queries><intent><action android:name="android.speech.RecognitionService" /></intent></queries>'
  }
]

export function allowDictation(xml) {
  const match = /<manifest\b[^>]*>/s.exec(xml)
  if (!match) {
    throw new Error('no <manifest> element in the Android manifest')
  }
  const missing = DICTATION_ENTRIES.filter(({ present }) => !present.test(xml))
    .map(({ entry }) => `\n    ${entry}`)
    .join('')
  const end = match.index + match[0].length
  return xml.slice(0, end) + missing + xml.slice(end)
}

const KOTLIN_SOURCES = ['DictationPlugin.kt', 'Recording.kt', 'KeywordJudge.kt', 'KeywordModel.kt', 'KeywordWatcher.kt', 'MicrophoneStream.kt', 'ClipboardPlugin.kt']
const DETECTOR_LIBRARIES = ['vosk-android.aar', 'jna.aar']
const DETECTOR_MODEL = 'keyword-model.zip'

export function withDetector(gradle) {
  const line = `implementation(files(${DETECTOR_LIBRARIES.map((name) => `"libs/${name}"`).join(', ')}))`
  if (gradle.includes(line)) {
    return gradle
  }
  const block = /^dependencies \{[ \t]*\n/m
  if (!block.test(gradle)) {
    throw new Error('no dependencies block in the Android build file')
  }
  return gradle.replace(block, (opening) => `${opening}    ${line}\n`)
}

const TRIAL_APPLICATION_ID = 'net.e_xode.drover.test'
const TRIAL_LABEL = 'Drover Essai'
const LABELS = ['app_name', 'main_activity_title']

function rewrite(text, pattern, replacement, missing) {
  if (!pattern.test(text)) {
    throw new Error(missing)
  }
  return text.replace(pattern, replacement)
}

export function trialIdentity(gradle, strings, number) {
  if (!Number.isInteger(number) || number < 1 || number > 99) {
    throw new Error('the trial number is not a whole number from 1 to 99')
  }
  let build = rewrite(gradle, /\bapplicationId\s*=\s*"[^"]*"/, `applicationId = "${TRIAL_APPLICATION_ID}"`, 'no applicationId in the Android build file')
  build = rewrite(build, /^([ \t]*versionCode\s*=\s*)(.+?)(?: \* 100 \+ \d+)?$/m, `$1$2 * 100 + ${number}`, 'no versionCode in the Android build file')
  build = rewrite(build, /^([ \t]*versionName\s*=\s*)(.+?)(?: \+ "-trial\.\d+")?$/m, `$1$2 + "-trial.${number}"`, 'no versionName in the Android build file')
  const labelled = LABELS.reduce(
    (xml, name) => rewrite(xml, new RegExp(`(<string name="${name}">)[^<]*(</string>)`), `$1"${TRIAL_LABEL}"$2`, `no ${name} in the Android strings`),
    strings
  )
  return { gradle: build, strings: labelled }
}

export function hardenManifest(xml) {
  const match = /<application\b[^>]*>/s.exec(xml)
  if (!match) {
    throw new Error('no <application> element in the Android manifest')
  }
  let tag = match[0]
  for (const [name, value] of Object.entries(BACKUP_ATTRIBUTES)) {
    const existing = new RegExp(`\\s${name}="[^"]*"`)
    tag = existing.test(tag)
      ? tag.replace(existing, ` ${name}="${value}"`)
      : tag.replace(/^<application\b/, `<application ${name}="${value}"`)
  }
  return xml.slice(0, match.index) + tag + xml.slice(match.index + match[0].length)
}

export function isHardened(xml) {
  const tag = /<application\b[^>]*>/s.exec(xml)?.[0] || ''
  return Object.entries(BACKUP_ATTRIBUTES).every(([name, value]) => tag.includes(`${name}="${value}"`))
}

export function setTargetSdk(gradle, level) {
  if (!/^[1-9]\d*$/.test(String(level))) {
    throw new Error('the Android target API level is not a number')
  }
  const declared = /\btargetSdk\s*=\s*\d+/
  if (!declared.test(gradle)) {
    throw new Error('no targetSdk in the Android build file')
  }
  return gradle.replace(declared, `targetSdk = ${level}`)
}

export function resizeForKeyboard(xml) {
  const match = /<activity\b[^>]*android:name="\.MainActivity"[^>]*>/s.exec(xml)
  if (!match) {
    throw new Error('no .MainActivity activity in the Android manifest')
  }
  const name = 'android:windowSoftInputMode'
  const existing = new RegExp(`\\s${name}="[^"]*"`)
  const tag = existing.test(match[0])
    ? match[0].replace(existing, ` ${name}="adjustResize"`)
    : match[0].replace(/^<activity\b/, `<activity ${name}="adjustResize"`)
  return xml.slice(0, match.index) + tag + xml.slice(match.index + match[0].length)
}

export function activitySource(generated, ours) {
  const declared = /^package [^\n]+$/m.exec(generated)
  const expected =
    /class MainActivity\s*:\s*TauriActivity\(\)/.test(generated) &&
    generated.includes('enableEdgeToEdge()') &&
    (generated.match(/\bfun /g) || []).length === 1
  const applied = generated.includes('fun keepAboveKeyboard(')
  if (!declared || (!expected && !applied)) {
    throw new Error('the generated MainActivity is not the one this build knows how to replace')
  }
  return ours.replace(/^package [^\n]+$/m, declared[0])
}

function main() {
  const root = join(dirname(fileURLToPath(import.meta.url)), '..')
  const module = join(root, 'src-tauri', 'gen', 'android', 'app')
  const app = join(module, 'src', 'main')
  const gradle = join(module, 'build.gradle.kts')
  const targetSdk = process.argv[2]
  const detector = process.argv[3]
  if (!detector) {
    throw new Error('the folder of the keyword detector is not given')
  }
  const strings = join(app, 'res', 'values', 'strings.xml')
  const { number } = JSON.parse(readFileSync(join(root, 'src', 'shared', 'trial.json'), 'utf8'))
  const trial = trialIdentity(withDetector(setTargetSdk(readFileSync(gradle, 'utf8'), targetSdk)), readFileSync(strings, 'utf8'), number)
  writeFileSync(gradle, trial.gradle)
  writeFileSync(strings, trial.strings)
  mkdirSync(join(module, 'libs'), { recursive: true })
  for (const library of DETECTOR_LIBRARIES) {
    copyFileSync(join(detector, library), join(module, 'libs', library))
  }
  mkdirSync(join(app, 'assets'), { recursive: true })
  copyFileSync(join(detector, DETECTOR_MODEL), join(app, 'assets', DETECTOR_MODEL))
  copyFileSync(join(root, 'src-tauri', 'android', 'keyword.pro'), join(module, 'keyword.pro'))
  const manifest = join(app, 'AndroidManifest.xml')
  const hardened = resizeForKeyboard(hardenManifest(readFileSync(manifest, 'utf8')))
  if (!isHardened(hardened)) {
    throw new Error('the Android manifest could not be hardened')
  }
  writeFileSync(manifest, allowDictation(hardened))
  mkdirSync(join(app, 'res', 'xml'), { recursive: true })
  copyFileSync(join(root, 'src-tauri', 'android', 'data_extraction_rules.xml'), join(app, 'res', 'xml', 'data_extraction_rules.xml'))
  const sources = join(app, 'java', 'net', 'e_xode', 'drover')
  const activity = join(sources, 'MainActivity.kt')
  writeFileSync(activity, activitySource(readFileSync(activity, 'utf8'), readFileSync(join(root, 'src-tauri', 'android', 'MainActivity.kt'), 'utf8')))
  for (const source of KOTLIN_SOURCES) {
    copyFileSync(join(root, 'src-tauri', 'android', source), join(sources, source))
  }
  process.stdout.write(`Android project: API ${targetSdk} targeted, system backup and device transfer disabled, resized above the keyboard, dictation and the keyword detector added with the microphone permission, installed as the trial application ${number}\n`)
}

if (import.meta.url === pathToFileURL(process.argv[1] || '').href) {
  main()
}
