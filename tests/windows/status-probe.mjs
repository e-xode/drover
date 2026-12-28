import { appendFileSync } from 'node:fs'

const QUERY = '\x1b]7501;?\x1b\\'
const OPENING = `probe-started\r\n${QUERY}\x1b[?2026$p\x1b[c`
const WORKING = '\x1b]7501;state=working:id=probe:msg=c2VjcmV0:app=probe\x07'
const FORCED = '\x1b]7501;state=working:id=forced\x07probe-forced\r\n'
const BLOCKED = '\x1b]7501;state=blocked:kind=permission:id=probe\x1b\\probe-blocked\r\n'
const PAINTED = '\x1b[?1049h\x1b[2J\x1b[5;3Hprobe-alt-screen'
const LEFT = '\x1b[?1049lprobe-bye\r\n'
const ATTRIBUTES = '\x1b[?'
const HANDSHAKE_MAX = 4000
const LISTENING = 1500
const PAUSE = 50

const result = process.argv[2]
const started = Date.now()
const state = { listening: true, timed: true, heard: '', line: '' }

const note = (text) => appendFileSync(result, `${text}\n`)
const say = (text) => process.stdout.write(text)
const hex = (text) => Buffer.from(text, 'latin1').toString('hex')

function attributesSeen(all) {
  for (let start = all.indexOf(ATTRIBUTES); start >= 0; start = all.indexOf(ATTRIBUTES, start + 1)) {
    let end = start + ATTRIBUTES.length
    while (end < all.length && '0123456789;'.includes(all[end])) end += 1
    if (all[end] === 'c') return true
  }
  return false
}

function askAgain(label, then) {
  state.heard = ''
  state.listening = true
  say(QUERY)
  setTimeout(() => {
    state.listening = false
    note(`${label} ${hex(state.heard)}`)
    then()
  }, LISTENING)
}

function obey(command) {
  if (command === 'ask') return askAgain('asked', () => say('probe-asked\r\n'))
  if (command === 'force') return say(FORCED)
  if (command === 'block') return say(BLOCKED)
  if (command === 'paint') return say(PAINTED)
  if (command === 'size') return say(`probe-size-${process.stdout.columns}x${process.stdout.rows}\r\n`)
  if (command === 'quit') {
    say(LEFT)
    process.stdin.setRawMode(false)
    return process.exit(0)
  }
  return note(`typed ${hex(command)}`)
}

function typed(text) {
  for (const character of text) {
    if (character === '\r') {
      obey(state.line)
      state.line = ''
    } else {
      state.line += character
    }
  }
}

function settle() {
  const all = state.heard
  const complete = all.includes(QUERY) && attributesSeen(all)
  if (!complete && Date.now() - started < HANDSHAKE_MAX) return setTimeout(settle, PAUSE)
  state.timed = false
  note(`all ${hex(all)}`)
  note(`node ${process.version}`)
  return askAgain('again', () => {
    if (all.includes(QUERY)) say(WORKING)
    say('probe-ready\r\n')
  })
}

process.stdin.setRawMode(true)
process.stdin.on('data', (chunk) => {
  const text = chunk.toString('latin1')
  if (!state.listening) return typed(text)
  state.heard += text
  if (state.timed) note(`chunk ${Date.now() - started} ${hex(text)}`)
  return undefined
})
say(OPENING)
setTimeout(settle, PAUSE)
