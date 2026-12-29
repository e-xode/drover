import { describe, expect, it } from 'vitest'
import { KEPT_SESSIONS, MACHINE_TERMINALS, keptSessions, openTabs, shownFirst } from '../../src/shared/kept'

function tabs(session, count) {
  return Array.from({ length: count }, (_, index) => ({ tmuxName: `drv_${session}_bash_${index + 1}` }))
}

function fleetOf(counts) {
  return ({ machineId, session }) => {
    const count = counts[`${machineId}/${session}`]
    return count === undefined ? null : { machine: { id: machineId }, session: { name: session, tabs: tabs(session, count) } }
  }
}

function at(machineId, session) {
  return { machineId, session }
}

function names(kept) {
  return kept.map((item) => `${item.machineId}/${item.name}`)
}

const everywhere = () => true

describe('recently shown sessions', () => {
  it('puts the shown session first, once', () => {
    expect(shownFirst([at('m1', 'a'), at('m1', 'b')], at('m1', 'b'))).toEqual([at('m1', 'b'), at('m1', 'a')])
    expect(shownFirst([at('m1', 'a')], at('m2', 'a'))).toEqual([at('m2', 'a'), at('m1', 'a')])
    expect(shownFirst([at('m1', 'a')], null)).toEqual([at('m1', 'a')])
  })

  it('keeps five sessions and evicts the least recently shown', () => {
    const counts = Object.fromEntries(['a', 'b', 'c', 'd', 'e', 'f'].map((name) => [`m1/${name}`, 1]))
    const recent = ['e', 'd', 'c', 'b', 'a'].map((name) => at('m1', name))
    const kept = keptSessions({ shown: at('m1', 'f'), recent, find: fleetOf(counts), keeps: everywhere })
    expect(KEPT_SESSIONS).toBe(5)
    expect(names(kept)).toEqual(['m1/f', 'm1/e', 'm1/d', 'm1/c', 'm1/b'])
    expect(kept.map((item) => item.visible)).toEqual([true, false, false, false, false])
  })

  it('shows again a kept session without losing the others', () => {
    const counts = { 'm1/a': 1, 'm1/b': 1, 'm1/c': 1 }
    const recent = [at('m1', 'c'), at('m1', 'b'), at('m1', 'a')]
    const kept = keptSessions({ shown: at('m1', 'a'), recent, find: fleetOf(counts), keeps: everywhere })
    expect(names(kept)).toEqual(['m1/a', 'm1/c', 'm1/b'])
  })

  it('never opens more than eight terminals on one machine', () => {
    const counts = { 'm1/a': 3, 'm1/b': 3, 'm1/c': 3, 'm1/d': 1, 'm2/x': 4 }
    const recent = [at('m1', 'b'), at('m2', 'x'), at('m1', 'c'), at('m1', 'd')]
    const kept = keptSessions({ shown: at('m1', 'a'), recent, find: fleetOf(counts), keeps: everywhere })
    expect(MACHINE_TERMINALS).toBe(8)
    expect(names(kept)).toEqual(['m1/a', 'm1/b', 'm2/x'])
  })

  it('counts each machine apart', () => {
    const counts = { 'm1/a': 8, 'm2/x': 8, 'm3/y': 8 }
    const kept = keptSessions({ shown: at('m1', 'a'), recent: [at('m2', 'x'), at('m3', 'y')], find: fleetOf(counts), keeps: everywhere })
    expect(names(kept)).toEqual(['m1/a', 'm2/x', 'm3/y'])
  })

  it('always keeps the shown session, alone on its machine when it fills it', () => {
    const counts = { 'm1/big': 12, 'm1/a': 1 }
    const kept = keptSessions({ shown: at('m1', 'big'), recent: [at('m1', 'a')], find: fleetOf(counts), keeps: everywhere })
    expect(names(kept)).toEqual(['m1/big'])
  })

  it('evicts a kept session when the shown one gains a tab too many', () => {
    const recent = [at('m1', 'b')]
    const before = keptSessions({ shown: at('m1', 'a'), recent, find: fleetOf({ 'm1/a': 4, 'm1/b': 4 }), keeps: everywhere })
    const after = keptSessions({ shown: at('m1', 'a'), recent, find: fleetOf({ 'm1/a': 5, 'm1/b': 4 }), keeps: everywhere })
    expect(names(before)).toEqual(['m1/a', 'm1/b'])
    expect(names(after)).toEqual(['m1/a'])
  })

  it('releases a hidden session as soon as it is no longer the shown one', () => {
    const counts = { 'm1/a': 1, 'm1/b': 2, 'm1/c': 1 }
    const aside = ({ machineId, session }) => machineId === 'm1' && session === 'b'
    const others = keptSessions({ shown: at('m1', 'a'), recent: [at('m1', 'b'), at('m1', 'c')], find: fleetOf(counts), keeps: everywhere, aside })
    expect(names(others)).toEqual(['m1/a', 'm1/c'])
    const itself = keptSessions({ shown: at('m1', 'b'), recent: [at('m1', 'a')], find: fleetOf(counts), keeps: everywhere, aside })
    expect(names(itself)).toEqual(['m1/b', 'm1/a'])
    expect(itself[0].visible).toBe(true)
  })

  it('drops a session that is gone, renamed, or whose machine is gone', () => {
    const recent = [at('m1', 'renamed-away'), at('m9', 'a'), at('m1', 'b')]
    const kept = keptSessions({ shown: at('m1', 'a'), recent, find: fleetOf({ 'm1/a': 1, 'm1/b': 1 }), keeps: everywhere })
    expect(names(kept)).toEqual(['m1/a', 'm1/b'])
  })

  it('drops the hidden sessions of a machine that lost its connection, never the shown one', () => {
    const counts = { 'm1/a': 1, 'm1/b': 1, 'm2/x': 1 }
    const recent = [at('m1', 'b'), at('m2', 'x')]
    const kept = keptSessions({ shown: at('m1', 'a'), recent, find: fleetOf(counts), keeps: (machineId) => machineId !== 'm1' })
    expect(names(kept)).toEqual(['m1/a', 'm2/x'])
  })

  it('keeps nothing hidden while the key is locked', () => {
    const counts = { 'm1/a': 1, 'm1/b': 1 }
    const kept = keptSessions({ shown: at('m1', 'a'), recent: [at('m1', 'b')], find: fleetOf(counts), keeps: () => false })
    expect(names(kept)).toEqual(['m1/a'])
  })

  it('keeps the recent sessions when none is shown', () => {
    const kept = keptSessions({ shown: null, recent: [at('m1', 'a')], find: fleetOf({ 'm1/a': 2 }), keeps: everywhere })
    expect(names(kept)).toEqual(['m1/a'])
    expect(kept[0].visible).toBe(false)
  })
})

describe('tabs opened in a session', () => {
  it('opens the shown tab alone until it has settled', () => {
    const list = tabs('api', 3)
    expect(openTabs(list, list[1].tmuxName, { settled: false })).toEqual([list[1]])
    expect(openTabs(list, list[1].tmuxName, { settled: true })).toEqual(list)
  })

  it('opens at most eight tabs, the shown one among them, in their order', () => {
    const list = tabs('api', 11)
    const first = openTabs(list, list[0].tmuxName)
    const last = openTabs(list, list[10].tmuxName)
    expect(first).toEqual(list.slice(0, 8))
    expect(last).toEqual([...list.slice(0, 7), list[10]])
  })

  it('opens the first eight tabs when the shown one is unknown', () => {
    const list = tabs('api', 9)
    expect(openTabs(list, '')).toEqual(list.slice(0, 8))
  })
})
