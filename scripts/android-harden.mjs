import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath, pathToFileURL } from 'node:url'

const BACKUP_ATTRIBUTES = {
  'android:allowBackup': 'false',
  'android:fullBackupContent': 'false',
  'android:dataExtractionRules': '@xml/data_extraction_rules'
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

function main() {
  const root = join(dirname(fileURLToPath(import.meta.url)), '..')
  const module = join(root, 'src-tauri', 'gen', 'android', 'app')
  const app = join(module, 'src', 'main')
  const gradle = join(module, 'build.gradle.kts')
  const targetSdk = process.argv[2]
  writeFileSync(gradle, setTargetSdk(readFileSync(gradle, 'utf8'), targetSdk))
  const manifest = join(app, 'AndroidManifest.xml')
  const hardened = hardenManifest(readFileSync(manifest, 'utf8'))
  if (!isHardened(hardened)) {
    throw new Error('the Android manifest could not be hardened')
  }
  writeFileSync(manifest, hardened)
  mkdirSync(join(app, 'res', 'xml'), { recursive: true })
  copyFileSync(join(root, 'src-tauri', 'android', 'data_extraction_rules.xml'), join(app, 'res', 'xml', 'data_extraction_rules.xml'))
  process.stdout.write(`Android project: API ${targetSdk} targeted, system backup and device transfer disabled\n`)
}

if (import.meta.url === pathToFileURL(process.argv[1] || '').href) {
  main()
}
