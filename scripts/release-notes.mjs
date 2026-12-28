import { readFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'

const ROOT = new URL('..', import.meta.url)
const PLAIN_VERSION = /^\d+\.\d+\.\d+$/
const DATED_HEADING = /^## \[[^\]]+\] - \d{4}-\d{2}-\d{2}$/
const FENCE = /^\s*(?:```|~~~)/
const STARTS_A_BLOCK = /^\s*(?:[-*+] |\d+[.)] |#{1,6} |\||>)/

function joinWrappedLines(lines) {
  const joined = []
  let insideFence = false
  let wraps = false
  for (const line of lines) {
    if (FENCE.test(line)) {
      insideFence = !insideFence
      joined.push(line)
      wraps = false
    } else if (insideFence) {
      joined.push(line)
    } else if (line.trim() === '') {
      joined.push('')
      wraps = false
    } else if (STARTS_A_BLOCK.test(line) || !wraps) {
      joined.push(line.trimEnd())
      wraps = !/^\s*(?:#|\|)/.test(line)
    } else {
      joined[joined.length - 1] += ` ${line.trim()}`
    }
  }
  return joined
}

export function releaseNotes(changelog, version) {
  if (!PLAIN_VERSION.test(version)) {
    throw new Error(`${version} is not a version of the form X.Y.Z`)
  }
  const lines = changelog.split(/\r?\n/)
  const headings = lines.flatMap((line, index) => (line.startsWith(`## [${version}]`) ? [index] : []))
  if (headings.length === 0) {
    throw new Error(`CHANGELOG.md has no section for ${version}`)
  }
  if (headings.length > 1) {
    throw new Error(`CHANGELOG.md has ${headings.length} sections for ${version}`)
  }
  const heading = lines[headings[0]]
  if (!DATED_HEADING.test(heading)) {
    throw new Error(`the section of ${version} has no date: "${heading}"`)
  }
  const rest = lines.slice(headings[0] + 1)
  const next = rest.findIndex((line) => line.startsWith('## ['))
  const section = joinWrappedLines(next === -1 ? rest : rest.slice(0, next))
  if (!section.some((line) => line.trim() !== '' && !line.startsWith('#'))) {
    throw new Error(`the section of ${version} is empty`)
  }
  return `${section.join('\n').trim()}\n`
}

function main() {
  const version = process.argv[2] ?? JSON.parse(readFileSync(new URL('package.json', ROOT), 'utf8')).version
  process.stdout.write(releaseNotes(readFileSync(new URL('CHANGELOG.md', ROOT), 'utf8'), version))
}

if (import.meta.url === pathToFileURL(process.argv[1] || '').href) {
  try {
    main()
  } catch (err) {
    console.error(err.message)
    process.exitCode = 1
  }
}
