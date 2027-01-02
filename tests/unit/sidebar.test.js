import { createSSRApp } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { compile } from 'sass-embedded'
import { beforeAll, describe, expect, it } from 'vitest'
import SideBar from '../../src/components/SideBar.vue'
import { openBackend } from '../../src/backend'
import { i18n } from '../../src/i18n'
import { actions, fleet } from '../../src/stores/fleet'

const MOVES = ['width', 'min-width', 'max-width', 'height', 'min-height', 'margin', 'margin-left', 'margin-right', 'padding', 'padding-left', 'padding-right', 'display', 'position', 'flex', 'gap', 'left', 'right', 'top', 'border-width', 'font-size', 'font-weight']

function rulesOf(css) {
  return [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)].map(([, selector, body]) => ({
    selector: selector.trim(),
    properties: body.split(';').map((line) => line.split(':')[0].trim()).filter(Boolean)
  }))
}

describe('the row of a session in the sidebar', () => {
  let html
  let rules

  beforeAll(async () => {
    await openBackend()
    await actions.start()
    fleet.sessions.m1.push({ name: 'notes', label: 'notes', tabs: [{ tmuxName: 'drv_notes_bash_1', kind: 'bash', index: 1, state: null }] })
    html = await renderToString(createSSRApp(SideBar).use(i18n))
    rules = rulesOf(compile('src/components/SideBar.scss').css)
  })

  it('holds its state in a column before the name, empty when it has none', () => {
    const rows = [...html.matchAll(/<button class="session[ "][^>]*>(.*?)<\/button>/gs)].map(([, row]) => row)
    const listed = fleet.machines.flatMap((machine) => fleet.sessions[machine.id] || [])
    expect(rows.length).toBe(listed.length)
    for (const row of rows) {
      expect(row.indexOf('session__state')).toBeGreaterThan(-1)
      expect(row.indexOf('session__state')).toBeLessThan(row.indexOf('session__name'))
      expect(row.indexOf('session__name')).toBeLessThan(row.indexOf('session__count'))
    }
    const marked = rows.filter((row) => row.includes('state-mark'))
    expect(marked.length).toBeGreaterThan(0)
    expect(marked.length).toBeLessThan(rows.length)
    expect(marked.every((row) => row.indexOf('state-mark') < row.indexOf('session__name'))).toBe(true)
  })

  it('moves and resizes nothing under the pointer or the keyboard focus', () => {
    const reached = rules.filter(({ selector }) => /\.(machine__session|session)\b[^,]*:(hover|focus)/.test(selector))
    expect(reached.length).toBeGreaterThan(0)
    const moving = reached.flatMap(({ selector, properties }) => properties.filter((name) => MOVES.includes(name)).map((name) => `${selector} ${name}`))
    expect(moving).toEqual([])
  })

  it('reddens the trash under the pointer only', () => {
    const red = rules.filter(({ selector }) => selector.includes('session__delete') && selector.includes(':'))
    expect(red.map(({ selector }) => selector)).toEqual(['.machine__session .session__aside.session__delete:hover'])
  })
})

describe('a machine in error in the sidebar', () => {
  const sectionOf = (html, label) => html.split('<section').find((section) => section.includes(`>${label}</span>`))
  const render = () => renderToString(createSSRApp(SideBar).use(i18n))
  let machine

  beforeAll(async () => {
    await openBackend()
    await actions.start()
    machine = fleet.machines.find(({ id }) => fleet.status[id]?.error)
  })

  it('shows its message and button while open', async () => {
    actions.fold(machine.id, false)
    const section = sectionOf(await render(), machine.label)
    expect(section).toContain('machine__notice')
    expect(section).toContain('machine__actions')
  })

  it.each(['password_unavailable', 'password_second_step'])('offers to open the machine on %s', async (code) => {
    const kept = fleet.status[machine.id]
    actions.fold(machine.id, false)
    fleet.status[machine.id] = { ...kept, state: 'error', error: { code } }
    const section = sectionOf(await render(), machine.label)
    fleet.status[machine.id] = kept
    expect(section).toContain(i18n.global.t('machines.fix'))
  })

  it('shows only its line once folded', async () => {
    actions.fold(machine.id, true)
    const section = sectionOf(await render(), machine.label)
    expect(section).not.toContain('machine__notice')
    expect(section).not.toContain('error-text')
    expect(section).toContain('machine__dot')
    actions.fold(machine.id, false)
  })
})

describe('the engine update under a Windows machine', () => {
  const sectionOf = (html, label) => html.split('<section').find((section) => section.includes(`>${label}</span>`))
  const render = async (machine, status) => {
    fleet.status[machine.id] = { state: 'ok', error: null, needs: null, outdated: false, unsaved: false, ...status }
    fleet.windows[machine.id] = true
    return sectionOf(await renderToString(createSSRApp(SideBar).use(i18n)), machine.label)
  }
  let machine

  beforeAll(async () => {
    await openBackend()
    await actions.start()
    machine = fleet.machines[0]
    actions.fold(machine.id, false)
  })

  it('says only to update the engine when the engine cannot share', async () => {
    const section = await render(machine, { lacksNames: true })
    expect(section).toContain('machine__update')
    expect(section).toContain(i18n.global.t('machines.engineUpdatePlain'))
    expect(section).not.toContain(i18n.global.t('machines.engineUpdate'))
    expect(section).not.toContain(i18n.global.t('machines.engineUpdateWindows'))
  })

  it('keeps its label and the restart warning where the engine is outdated', async () => {
    const section = await render(machine, { outdated: true, lacksNames: true })
    expect(section).toContain(i18n.global.t('machines.engineUpdate'))
    expect(section).toContain(i18n.global.t('machines.engineUpdateWindows'))
  })

  it('shows nothing where the engine already shares, or once folded', async () => {
    expect(await render(machine, {})).not.toContain('machine__update')
    actions.fold(machine.id, true)
    expect(await render(machine, { lacksNames: true })).not.toContain('machine__update')
    actions.fold(machine.id, false)
  })
})
