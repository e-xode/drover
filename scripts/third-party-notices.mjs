import { execFileSync } from 'node:child_process'
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { basename, dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..')
const OUTPUT = join(ROOT, 'THIRD_PARTY_NOTICES.txt')
const SHIPPED = [
  { root: 'drover', targets: ['x86_64-unknown-linux-gnu', 'x86_64-pc-windows-msvc', 'aarch64-linux-android'] },
  { root: 'drover-engine', targets: ['x86_64-unknown-linux-musl', 'x86_64-pc-windows-msvc'] }
]
const LICENCE_FILE = /^(licen[cs]e|copying|copyright|notice|unlicense|thirdpartynotices)(?!.*\.(rs|js|ts|json)$)/i
const NOT_SHIPPED = /\/node_modules\/|\/vendor\/dbus\//
const RULE = '='.repeat(80)

const TEXT_MISSING_FROM_PACKAGE = {
  '@vue/devtools-api': 'vue-devtools-api',
  'alloc-stdlib': 'alloc-stdlib',
  dasp_sample: 'Apache-2.0',
  delegate: 'Apache-2.0',
  dlopen2: 'dlopen2',
  dlopen2_derive: 'dlopen2',
  earshot: 'Apache-2.0',
  'jni-sys-macros': 'Apache-2.0',
  'libappindicator-sys': 'Apache-2.0',
  ndk: 'Apache-2.0',
  'ndk-context': 'Apache-2.0',
  'ndk-sys': 'Apache-2.0',
  pageant: 'Apache-2.0',
  russh: 'Apache-2.0',
  'russh-cryptovec': 'Apache-2.0',
  'russh-util': 'Apache-2.0',
  selectors: 'MPL-2.0',
  'webview2-com': 'webview2-com',
  'webview2-com-macros': 'webview2-com',
  'webview2-com-sys': 'webview2-com'
}

const BUNDLED_WITH_INSTALLERS = [
  { name: 'Rust standard library', licence: 'MIT OR Apache-2.0', source: 'https://github.com/rust-lang/rust', files: ['Apache-2.0'] },
  { name: 'musl libc (linked into the session engine for Linux servers)', licence: 'MIT', source: 'https://musl.libc.org', files: ['musl'] },
  { name: 'Microsoft Windows console host, conpty.dll and OpenConsole.exe of the package Microsoft.Windows.Console.ConPTY 1.25.261218001, unmodified and signed by Microsoft (carried by every package, installed on Windows machines only)', licence: 'MIT', source: 'https://github.com/microsoft/terminal and https://www.nuget.org/packages/Microsoft.Windows.Console.ConPTY/1.25.261218001', files: ['conpty'] },
  { name: 'Microsoft WebView2 loader (Windows)', licence: 'BSD-3-Clause', source: 'https://www.nuget.org/packages/Microsoft.Web.WebView2', files: ['webview2-loader'] },
  { name: 'NSIS (Windows installer)', licence: 'Zlib AND bzip2-1.0.6 AND CPL-1.0', source: 'https://nsis.sourceforge.io', files: ['nsis'] },
  { name: 'Vosk 0.3.75 speech recognition library and its French model vosk-model-small-fr-0.22 (Android, keyword detector)', licence: 'Apache-2.0', source: 'https://github.com/alphacep/vosk-api and https://alphacephei.com/vosk/models', files: ['Apache-2.0'] },
  { name: 'Vosk 0.3.45 speech recognition library, of its Python packages on PyPI, and its French model vosk-model-small-fr-0.22 (Linux and Windows, keyword detector)', licence: 'Apache-2.0', source: 'https://github.com/alphacep/vosk-api, https://pypi.org/project/vosk/0.3.45 and https://alphacephei.com/vosk/models', files: ['Apache-2.0'] },
  { name: 'Kaldi (linked into Vosk)', licence: 'Apache-2.0', source: 'https://github.com/alphacep/kaldi', files: ['Apache-2.0'] },
  { name: 'OpenFst 1.8.0 (linked into Vosk)', licence: 'Apache-2.0', source: 'https://github.com/alphacep/openfst', files: ['Apache-2.0'] },
  { name: 'OpenBLAS 0.3.20 (linked into Vosk)', licence: 'BSD-3-Clause', source: 'https://github.com/OpenMathLib/OpenBLAS', files: ['openblas'] },
  { name: 'CLAPACK 3.2.1 (linked into Vosk)', licence: 'BSD-3-Clause', source: 'https://github.com/alphacep/clapack', files: ['clapack'] },
  { name: 'libf2c (linked into Vosk)', licence: 'HPND', source: 'https://www.netlib.org/f2c', files: ['libf2c'] },
  { name: 'GCC runtime libraries libgcc and libstdc++ 10 (libgcc_s_seh-1.dll and libstdc++-6.dll, Windows, used by Vosk)', licence: 'GPL-3.0-or-later WITH GCC-exception-3.1', source: 'https://gcc.gnu.org and https://packages.debian.org/source/bullseye/gcc-mingw-w64', files: ['gcc-runtime'] },
  { name: 'winpthreads (libwinpthread-1.dll, Windows, used by Vosk)', licence: 'MIT AND BSD-3-Clause', source: 'https://github.com/mingw-w64/mingw-w64/tree/master/mingw-w64-libraries/winpthreads', files: ['winpthreads'] },
  { name: 'MinGW-w64 runtime (linked into the Windows files of Vosk)', licence: 'ZPL-2.1 and the other licences of its text', source: 'https://github.com/mingw-w64/mingw-w64', files: ['mingw-w64-runtime'] },
  { name: 'Java Native Access 5.18.1 (Android, used by Vosk), taken under the Apache licence', licence: 'Apache-2.0', source: 'https://github.com/java-native-access/jna', files: ['Apache-2.0'] },
  { name: 'libffi (linked into Java Native Access, Android)', licence: 'MIT', source: 'https://github.com/libffi/libffi', files: ['libffi'] },
  { name: 'AndroidX, Material Components and Kotlin libraries (Android)', licence: 'Apache-2.0', source: 'https://maven.google.com and https://github.com/JetBrains/kotlin', files: ['Apache-2.0'] }
]

const HEADER = `Third-party notices for Drover

Drover is published under the MIT licence. Its installers contain the components listed below,
each under its own licence. The number after a component refers to a licence text further down.

The source code of every component is available at the address given for it. This includes the
components under the Mozilla Public License 2.0, which Drover uses unmodified.

The .deb and .rpm packages use WebKitGTK and GTK of the system and contain neither.
`

function storedText(name) {
  return readFileSync(join(ROOT, 'scripts', 'licences', `${name}.txt`), 'utf8')
}

function licenceTexts(name, directory) {
  const texts = readdirSync(directory, { recursive: true, withFileTypes: true })
    .filter(entry => !entry.isDirectory() && LICENCE_FILE.test(entry.name))
    .map(entry => join(entry.parentPath, entry.name))
    .filter(path => !NOT_SHIPPED.test(path.slice(directory.length)))
    .sort()
    .map(path => readFileSync(path, 'utf8'))
  if (texts.length) {
    return texts
  }
  if (!TEXT_MISSING_FROM_PACKAGE[name]) {
    throw new Error(`${name} has no licence text: add it to TEXT_MISSING_FROM_PACKAGE`)
  }
  return [storedText(TEXT_MISSING_FROM_PACKAGE[name])]
}

function shippedCrates(root, target) {
  const metadata = JSON.parse(execFileSync(
    'cargo',
    ['metadata', '--locked', '--format-version', '1', '--filter-platform', target],
    { cwd: ROOT, encoding: 'utf8', maxBuffer: 1 << 28 }
  ))
  const nodes = new Map(metadata.resolve.nodes.map(node => [node.id, node]))
  const pending = metadata.packages.filter(entry => entry.name === root).map(entry => entry.id)
  const seen = new Set(pending)
  while (pending.length) {
    for (const dependency of nodes.get(pending.pop()).deps) {
      if (dependency.dep_kinds.some(({ kind }) => kind === null) && !seen.has(dependency.pkg)) {
        seen.add(dependency.pkg)
        pending.push(dependency.pkg)
      }
    }
  }
  return metadata.packages.filter(entry => seen.has(entry.id) && entry.source)
}

function crates() {
  const found = new Map()
  for (const entry of SHIPPED.flatMap(({ root, targets }) => targets.flatMap(target => shippedCrates(root, target)))) {
    found.set(entry.id, {
      name: `${entry.name} ${entry.version}`,
      licence: entry.license || `see ${basename(entry.license_file)}`,
      source: `https://crates.io/crates/${entry.name}/${entry.version}`,
      texts: licenceTexts(entry.name, dirname(entry.manifest_path))
    })
  }
  return [...found.values()]
}

function npmPackages() {
  const lock = JSON.parse(readFileSync(join(ROOT, 'package-lock.json'), 'utf8'))
  return Object.entries(lock.packages)
    .filter(([path, entry]) => path && !entry.dev)
    .map(([path, entry]) => {
      const name = path.split('node_modules/').pop()
      return {
        name: `${name} ${entry.version}`,
        licence: entry.license,
        source: `https://www.npmjs.com/package/${name}/v/${entry.version}`,
        texts: licenceTexts(name, join(ROOT, path))
      }
    })
}

function render(sections) {
  const numbers = new Map()
  const numberOf = text => {
    const clean = text.replace(/\r\n?/g, '\n').replace(/[ \t\f]+$/gm, '').replace(/^\n+|\n+$/g, '')
    const key = clean.replace(/\s+/g, ' ')
    if (!numbers.has(key)) {
      numbers.set(key, { number: numbers.size + 1, clean })
    }
    return numbers.get(key).number
  }
  const lists = sections.map(({ title, entries }) => {
    const lines = entries
      .sort((a, b) => (a.name < b.name ? -1 : 1))
      .map(({ name, licence, source, texts }) =>
        `${name}\n  ${licence} [${[...new Set(texts.map(numberOf))].join(', ')}]\n  ${source}\n`)
    return `${RULE}\n${title}\n${RULE}\n\n${lines.join('\n')}`
  })
  const texts = [...numbers.values()].map(({ number, clean }) => `${RULE}\nLicence text ${number}\n${RULE}\n\n${clean}\n`)
  return [HEADER, ...lists, ...texts].join('\n')
}

const notices = render([
  { title: 'Components bundled with the installers', entries: BUNDLED_WITH_INSTALLERS.map(entry => ({ ...entry, texts: entry.files.map(storedText) })) },
  { title: 'Rust crates', entries: crates() },
  { title: 'npm packages', entries: npmPackages() }
])

if (process.argv.includes('--check')) {
  if (readFileSync(OUTPUT, 'utf8') !== notices) {
    console.error('THIRD_PARTY_NOTICES.txt is out of date: run ./scripts/in-container.sh notices')
    process.exit(1)
  }
  process.stdout.write('THIRD_PARTY_NOTICES.txt is up to date\n')
} else {
  writeFileSync(OUTPUT, notices)
}
