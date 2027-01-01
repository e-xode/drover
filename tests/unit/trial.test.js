import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { SHOWN_VERSION } from '../../src/shared/about'
import { number } from '../../src/shared/trial.json'
import { version } from '../../package.json'

const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8')
const official = JSON.parse(read('src-tauri/tauri.conf.json'))

describe('the test application on a computer', () => {
  it('has its own identifier and names on Windows and Linux, beside an unchanged official one', () => {
    expect(official).toMatchObject({ identifier: 'net.e-xode.drover', productName: 'Drover' })
    for (const platform of ['linux', 'windows']) {
      const config = JSON.parse(read(`src-tauri/tauri.${platform}.conf.json`))
      expect(config).toMatchObject({ identifier: 'net.e-xode.drover.test', productName: 'Drover Essai', mainBinaryName: 'drover-essai' })
      expect(config.app.windows).toEqual([{ ...official.app.windows[0], title: 'Drover Essai' }])
    }
  })

  it('installs no file the official package installs', () => {
    expect(read('src-tauri/tauri.linux.conf.json')).not.toContain('metainfo')
    expect(read('scripts/build-linux.sh')).toContain('require_windows_engine_in "$TARGET_DIR/release/drover-essai"')
  })

  it('carries the identifier the core knows', () => {
    expect(read('crates/drover-core/src/trial.rs')).toContain('IDENTIFIER: &str = "net.e-xode.drover.test"')
  })

  it('offers only an entry of its own, never a file the official application writes', () => {
    expect(read('src/components/AgentHooks.vue')).toContain('hook.agent === REPLIER && hook.standing')
    expect(read('crates/drover-engine/src/hooks.rs')).toContain('SKILL_FOLDER: &str = "drover-essai"')
  })

  it('shows which trial it is', () => {
    expect(number).toBe(5)
    expect(SHOWN_VERSION).toBe(`${version} trial ${number}`)
  })
})
