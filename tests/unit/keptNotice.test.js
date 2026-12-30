import { readFileSync } from 'node:fs'
import { createSSRApp } from 'vue'
import { renderToString } from 'vue/server-renderer'
import { describe, expect, it } from 'vitest'
import KeptNotice from '../../src/components/KeptNotice.vue'
import en from '../../src/i18n/en.json'
import { i18n } from '../../src/i18n'

const rendered = (reason) => renderToString(createSSRApp(KeptNotice, { reason }).use(i18n))

describe('the notice of a kept dictation', () => {
  it('says why it waits and can be closed, which drops the text', async () => {
    for (const reason of ['waiting', 'unread', 'terminal', 'prompt', 'screen', 'agent']) {
      const html = await rendered(reason)
      expect(html).toContain(en.prompt.kept[reason])
      expect(html).toMatch(/<button[^>]*aria-label="Discard the dictation"/)
    }
  })

  it('is wired to the dictation of the tab on screen', () => {
    const pane = readFileSync(new URL('../../src/components/SessionPane.vue', import.meta.url), 'utf8')
    expect(pane).toMatch(/<KeptNotice v-if="keptReason" :key="activeTab"[^>]*:reason="keptReason" @discard="discard\(activeTab\)" \/>/)
  })
})
