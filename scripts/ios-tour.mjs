import { copyFileSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const TOUR = fileURLToPath(new URL('./ios-tour/tour.js', import.meta.url))
const DIST = fileURLToPath(new URL('../dist', import.meta.url))
const INSERTED = '<script src="/ios-tour.js"></script>'
const ANCHOR = '<script src="/theme-boot.js"></script>'

export function insertTour(dist) {
  const page = join(dist, 'index.html')
  const html = readFileSync(page, 'utf8')
  if (html.includes(INSERTED)) {
    return
  }
  if (!html.includes(ANCHOR)) {
    throw new Error(`${page} has no ${ANCHOR}`)
  }
  copyFileSync(TOUR, join(dist, 'ios-tour.js'))
  writeFileSync(page, html.replace(ANCHOR, `${INSERTED}\n    ${ANCHOR}`))
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  insertTour(DIST)
}
