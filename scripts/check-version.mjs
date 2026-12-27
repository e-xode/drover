import { readFileSync } from 'node:fs'

const root = new URL('..', import.meta.url)
const packageVersion = JSON.parse(readFileSync(new URL('package.json', root), 'utf8')).version
const cargoVersion = /\[workspace\.package\][^[]*?version = "([^"]+)"/s.exec(readFileSync(new URL('Cargo.toml', root), 'utf8'))?.[1]
const changelog = readFileSync(new URL('CHANGELOG.md', root), 'utf8')

if (packageVersion !== cargoVersion) {
  console.error(`package.json is ${packageVersion}, Cargo.toml is ${cargoVersion}`)
  process.exit(1)
}
if (!changelog.includes(`## [${packageVersion}]`) && !changelog.includes('## [Unreleased]')) {
  console.error(`CHANGELOG.md has no entry for ${packageVersion}`)
  process.exit(1)
}
process.stdout.write(`version ${packageVersion}\n`)
