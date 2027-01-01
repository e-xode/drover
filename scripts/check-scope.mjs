import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const OUT_OF_RUST_REACH = [/^src\//, /^tests\/(unit|browser)\//, /^docs\//, /^[^/]+\.md$/, /^index\.html$/, /^eslint\.config\.js$/]

export function reachesRust(paths) {
  return paths.length === 0 || paths.some((path) => !OUT_OF_RUST_REACH.some((pattern) => pattern.test(path)))
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  process.stdout.write(`rust=${reachesRust(readFileSync(0, 'utf8').split('\n').filter(Boolean))}\n`)
}
