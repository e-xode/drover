import { describe, expect, it } from 'vitest'
import { draftId, draftOf, holdReason, keepDraft, oneLine, spaced, spokenText, typedText, withSpoken } from '../../src/shared/prompt'

describe('the unsent text of a tab', () => {
  it('is kept per tab and forgotten once empty', () => {
    const one = draftId('m1', 'tab-1')
    const other = draftId('m1', 'tab-2')
    keepDraft(one, 'first')
    keepDraft(other, 'second')
    expect([draftOf(one), draftOf(other)]).toEqual(['first', 'second'])
    keepDraft(one, '')
    expect(draftOf(one)).toBe('')
    expect(draftOf(other)).toBe('second')
    keepDraft(other, '')
  })
})

describe('what is pasted into the terminal', () => {
  it('keeps lines and drops every other control character', () => {
    expect(typedText('one\r\ntwo\ttab\x1b[201~\x03\n\n  ')).toBe('one\ntwo\ttab[201~')
    expect(typedText('  \n ')).toBe('')
  })

  it('folds lines into one', () => {
    expect(oneLine('one \n\n two\nthree')).toBe('one two three')
  })
})

describe('dictated text', () => {
  it('has no control character or line separator', () => {
    expect(spokenText(' run\nthe\u2028tests\x1b\x03 ')).toBe('run the tests')
    expect(spokenText(null)).toBe('')
  })

  it('is added to what was written', () => {
    expect(withSpoken('', 'bonjour')).toBe('bonjour')
    expect(withSpoken('dis', 'bonjour')).toBe('dis bonjour')
    expect(withSpoken('dis ', 'bonjour')).toBe('dis bonjour')
    expect(withSpoken('dis', null)).toBe('dis')
  })
})

describe('dictated text in the terminal', () => {
  it('is kept apart from what is before the cursor', () => {
    expect(spaced('the tests', 'n')).toBe(' the tests')
    expect(spaced('the tests', ' ')).toBe('the tests')
    expect(spaced('the tests', '\u00a0')).toBe('the tests')
    expect(spaced('the tests', '')).toBe('the tests')
  })
})

describe('what holds the Enter back', () => {
  it('tells a tab that waits from states that could not be read', () => {
    expect(holdReason('ok', { state: { name: 'working' } })).toBe('')
    expect(holdReason('ok', {})).toBe('')
    expect(holdReason('ok', { state: { name: 'waiting' } })).toBe('waiting')
    expect(holdReason('busy', { state: { name: 'working' } })).toBe('unread')
    expect(holdReason('error', undefined)).toBe('unread')
    expect(holdReason('ok', undefined)).toBe('unread')
  })
})
