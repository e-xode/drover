import { describe, expect, it } from 'vitest'
import { echoes } from '../../src/shared/echo'

const READ = 'I fixed the export: it wrote nothing when the list was empty. The 42 tests pass.'
const LU = 'C’est corrigé : l’export n’écrivait rien quand la liste était vide. Les 42 tests passent.'

describe('a sentence that sounds like the reply being read', () => {
  it.each([
    ['two words in a row', 'tests pass', READ],
    ['three words in a row', 'list was empty', READ],
    ['two words in a row without their accents', 'etait vide', LU],
    ['four words with one of them misheard', 'wrote nothing wen the', READ],
    ['five words in a row', 'it wrote nothing when the', READ],
    ['five words among others', 'um it wrote nothing when the thing ran', READ],
    ['the words without their accents or capitals', 'LA LISTE ETAIT VIDE LES', LU],
    ['four words that share most of their pairs', 'wrote nothing when list', READ],
    ['a badly transcribed echo that keeps most pairs', 'fixed the export it wrote nothing then', READ]
  ])('is an echo with %s', (_, heard, spoken) => {
    expect(echoes(heard, spoken)).toBe(true)
  })

  it.each([
    ['one word', 'oui', 'Oui, c’est fait. Oui.'],
    ['two words of the reply that do not follow each other', 'export tests', READ],
    ['three words of the reply in another order', 'empty was list', READ],
    ['two words, one of them his own', 'tests again', READ],
    ['his own order', 'run the tests again, then show me the diff', READ],
    ['four words that share one pair and two words', 'run the tests again', 'All the tests pass.'],
    ['nothing read', 'run the tests again then show me', ''],
    ['nothing heard', '', READ]
  ])('is not with %s', (_, heard, spoken) => {
    expect(echoes(heard, spoken)).toBe(false)
  })
})
