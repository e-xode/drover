import { describe, expect, it, vi } from 'vitest'
import { MOST_SPOKEN, piecesOf, spokenText } from '../../src/shared/spokenText'

const PHRASES = { code: 'Code on screen.', table: 'Table on screen.', rest: 'The rest is on screen.' }
const said = (reply) => spokenText(reply, PHRASES)

describe('the reply as it is read aloud', () => {
  it('names a fenced block instead of reading it, once for blocks that follow each other', () => {
    expect(said('Done.\n\n```js\nconst secret = 1\n```\n~~~\nmore\n~~~\nTry it.')).toBe('Done. Code on screen. Try it.')
    expect(said('```\none\n```\nBetween.\n```\ntwo\n```')).toBe('Code on screen. Between. Code on screen.')
  })

  it('never reads a block that has no end', () => {
    expect(said('Here:\n````\nrm -rf /\n```\nstill code')).toBe('Here: Code on screen.')
  })

  it('names a table instead of reading it', () => {
    expect(said('Results:\n| Test | Result |\n|---|---|\n| export | passes |\nGood.')).toBe('Results: Table on screen. Good.')
    expect(said('Test | Result\n--- | ---\nexport | passes')).toBe('Table on screen.')
  })

  it('drops images and HTML, and keeps the text of a link', () => {
    expect(said('See ![shot](https://example.test/a.png)<br> [the guide](https://example.test/guide).')).toBe('See the guide.')
    expect(said('<!-- note -->Kept.')).toBe('Kept.')
  })

  it('reads a bare address as its host', () => {
    expect(said('Open https://docs.example.test/a/b?c=1.')).toBe('Open docs.example.test.')
  })

  it('writes nothing of the reply to the log for an address that cannot be read', () => {
    const error = vi.spyOn(console, 'error').mockImplementation(() => {})
    said('Open https://secret.example.test:99999999/token')
    expect(error).toHaveBeenCalled()
    expect(JSON.stringify(error.mock.calls.map((call) => call.map(String)))).not.toContain('secret')
    error.mockRestore()
  })

  it('keeps inline code and the last part of a long path', () => {
    expect(said('Run `npm test` on `src/shared/export.js` and `src/app.js`.')).toBe('Run npm test on export.js and src/app.js.')
    expect(said('A `List<String>` value.')).toBe('A List<String> value.')
    expect(said('Read /home/demo/project/notes.md now.')).toBe('Read notes.md now.')
    expect(said('Done on 2027/01/01.')).toBe('Done on 2027/01/01.')
  })

  it('drops the marks and ends each title and item with a full stop', () => {
    expect(said('## Summary\n- **first** item\n2) _second_ item!\n> quoted ~~text~~\n---\nsnake_case stays, as does C#.')).toBe(
      'Summary. first item. second item! quoted text snake_case stays, as does C#.'
    )
    expect(said('- [x] shipped')).toBe('shipped.')
  })

  it('drops emoji and invisible characters, and joins spaces', () => {
    expect(said('All   good \u{1F389}\u200B ✅\n\n\nnow.')).toBe('All good now.')
  })

  it('stops at the last sentence end before the limit', () => {
    const sentence = 'This sentence is repeated many times. '
    const spoken = said(sentence.repeat(40))
    expect(spoken.endsWith('times. The rest is on screen.')).toBe(true)
    expect(spoken.length).toBeLessThanOrEqual(MOST_SPOKEN + 1 + PHRASES.rest.length)
  })

  it('cuts between words when no sentence ends, and leaves a short reply whole', () => {
    const spoken = said('word '.repeat(300))
    expect(spoken.startsWith('word word')).toBe(true)
    expect(spoken.endsWith('word The rest is on screen.')).toBe(true)
    expect(said('x'.repeat(MOST_SPOKEN))).toHaveLength(MOST_SPOKEN)
  })

  it('says nothing for an empty reply', () => {
    expect(said('')).toBe('')
    expect(said('   \n![image](https://example.test/a.png)\n***')).toBe('')
    expect(said(null)).toBe('')
  })

  it('says nothing for a reply that holds no letter and no digit', () => {
    for (const reply of ['\u2014', '\u2026', '**\u2014**', '- ...']) {
      expect([reply, said(reply)]).toEqual([reply, ''])
    }
    expect(said('42')).toBe('42')
  })
})

describe('the pieces a reply is sent in', () => {
  const sentence = (length, end = '.') => `${'word '.repeat(length).slice(0, length - 2).trimEnd()}x${end}`
  const whole = (text) => {
    const pieces = piecesOf(text)
    expect(pieces.join(' ')).toBe(text)
    expect(pieces.every((piece) => piece.trim())).toBe(true)
    return pieces
  }

  it('leaves a short reply whole', () => {
    expect(whole('I fixed it.')).toEqual(['I fixed it.'])
    expect(whole('No end of sentence here')).toEqual(['No end of sentence here'])
  })

  it('keeps the first piece short, then lets the pieces grow', () => {
    const lengths = whole(Array.from({ length: 30 }, () => sentence(38)).join(' ')).map((piece) => piece.length)
    expect(lengths[0]).toBeLessThanOrEqual(60)
    expect(lengths[1]).toBeGreaterThan(lengths[0])
    expect(lengths[2]).toBeGreaterThan(lengths[1])
    expect(lengths[3]).toBeGreaterThan(lengths[2])
    expect(Math.max(...lengths)).toBeLessThanOrEqual(360)
  })

  it('joins very short sentences until the first piece is about forty characters', () => {
    const [first] = whole(`Done. Fixed. All tests pass now. ${sentence(60)} ${sentence(60)}`)
    expect(first).toBe('Done. Fixed. All tests pass now.')
  })

  it('cuts at a sentence end only, also after a closing quote or bracket', () => {
    const text = `It says "the export has been fixed today." (The tests for it all pass now!) Version 0.32 is ready? ${sentence(90)}`
    for (const piece of whole(text).slice(0, -1)) {
      expect(piece).toMatch(/[.!?…]["')]?$/)
    }
    expect(piecesOf(text)[0]).toBe('It says "the export has been fixed today."')
  })

  it('cuts a first sentence that is too long at a comma, else between words', () => {
    const clause = 'word '.repeat(20).trim()
    const commas = whole(`${clause}, ${clause}, ${clause}.`)
    expect(commas[0]).toBe(`${clause},`)
    const spaces = whole(`${'word '.repeat(60).trim()}.`)
    expect(spaces[0].length).toBeLessThanOrEqual(160)
    expect(spaces[0].endsWith('word')).toBe(true)
    const early = whole(`So, ${'word '.repeat(60).trim()}.`)
    expect(early[0].length).toBeGreaterThan(40)
  })

  it('starts a long first sentence at its first comma, semicolon or colon', () => {
    for (const mark of [',', ';', ':']) {
      const text = `${sentence(49, mark)} ${sentence(60)}`
      expect(text).toHaveLength(110)
      expect(whole(text)).toEqual([sentence(49, mark), sentence(60)])
    }
  })

  it('does not cut there a piece under forty characters, nor one less than half of what follows', () => {
    const early = `${sentence(39, ',')} ${sentence(70)}`
    expect(whole(early)).toEqual([early])
    const short = `${sentence(41, ',')} ${sentence(110)}`
    expect(whole(short)).toEqual([short])
    const tail = `${sentence(70, ',')} ${sentence(19)}`
    expect(whole(tail)).toEqual([tail])
  })

  it('keeps whole a first sentence of eighty characters or less', () => {
    const text = `${sentence(45, ',')} ${sentence(34)}`
    expect(text).toHaveLength(80)
    expect(whole(text)).toEqual([text])
  })

  it('never cuts inside a number', () => {
    const text = `${'word '.repeat(9)}took 3,5 seconds ${'word '.repeat(8).trim()}.`
    expect(text.length).toBeGreaterThan(80)
    expect(whole(text)).toEqual([text])
  })

  it('cuts after a colon written with a space before it', () => {
    const first = 'Voici la liste des changements que je viens de faire :'
    const rest = 'le partage des fichiers, puis les textes des réglages.'
    expect(whole(`${first} ${rest}`)).toEqual([first, rest])
  })

  it('never sends a piece that holds no letter and no digit', () => {
    const question = 'Before the checks that follow, I ask you : « Voulez-vous continuer ? »'
    expect(whole(question)).toEqual([question])
    for (const mark of ['!', '...']) {
      const text = `${sentence(90)} ${mark} ${sentence(90)}`
      expect(whole(text)).toEqual([`${sentence(90)} ${mark}`, sentence(90)])
    }
    expect(whole(`... ${sentence(90)}`)).toEqual([`... ${sentence(90)}`])
  })

  it('keeps a word that cannot be cut', () => {
    expect(whole(`${'x'.repeat(300)}.`)).toHaveLength(1)
  })
})
