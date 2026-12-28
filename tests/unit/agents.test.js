import { describe, expect, it } from 'vitest'
import en from '../../src/i18n/en.json'
import fr from '../../src/i18n/fr.json'
import { AGENTS } from '../../src/shared/agents'
import { kindLabelKey } from '../../src/shared/windows'

describe('the agents a tab can show', () => {
  it('are seventeen, each with a name in both languages', () => {
    expect(AGENTS).toHaveLength(17)
    expect(new Set(AGENTS).size).toBe(17)
    for (const agent of AGENTS) {
      expect(en.kinds[agent], agent).toBeTruthy()
      expect(fr.kinds[agent], agent).toBe(en.kinds[agent])
      expect(kindLabelKey(agent, true)).toBe(`kinds.${agent}`)
    }
  })

  it('has no name for a kind that is not on the list', () => {
    const named = Object.keys(en.kinds).filter((kind) => !['bash', 'powershell'].includes(kind))
    expect(named.sort()).toEqual([...AGENTS].sort())
  })
})
