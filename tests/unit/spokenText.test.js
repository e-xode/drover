import { describe, expect, it, vi } from 'vitest'
import { MOST_SPOKEN, spokenText } from '../../src/shared/spokenText'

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
