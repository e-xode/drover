import { describe, expect, it } from 'vitest'
import { endsWithCancel } from '../../src/shared/spokenCancel'

describe('the word that drops what was said', () => {
  it.each(['annule', 'Annule.', 'lance les tests, annule', 'annules', 'annulent !', 'never mind, cancel', 'annuler', 'Annulé.', 'je voudrais te dire non finalement annuler', 'lance les tests, non, annuler'])('drops « %s »', (said) => {
    expect(endsWithCancel(said)).toBe(true)
  })

  it.each(['ajoute un bouton annuler', 'le build est annulé', 'annule la dernière modification', 'préannule', 'il faut finalement pouvoir annuler', 'le canon annuler', '', null])('sends « %s »', (said) => {
    expect(endsWithCancel(said)).toBe(false)
  })
})
