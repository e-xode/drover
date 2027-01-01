import { i18n, resolveLocale } from '../i18n'

export const DOCS_FINISHED_SINCE = 1002

const HOUR_MS = 60 * 60 * 1000
const TRANSCRIPTS = [
  { name: 'three', hoursAgo: 20 },
  { name: 'two', hoursAgo: 3 },
  { name: 'one', hoursAgo: 2 }
]

export function keptInDemo(settings, now = Date.now()) {
  const locale = resolveLocale(settings.language)
  const transcripts = TRANSCRIPTS.map(({ name, hoursAgo }, index) => ({
    id: index + 1,
    at: now - hoursAgo * HOUR_MS,
    text: i18n.global.t(`demo.transcripts.${name}`, {}, { locale })
  }))
  return {
    'drover.collapsed': JSON.stringify(['m3']),
    'drover.hidden': JSON.stringify(['m1/notes']),
    'drover.quiet': JSON.stringify(['m4']),
    'drover.seen': JSON.stringify({ 'm1/drv_docs_opencode_1': DOCS_FINISHED_SINCE }),
    'drover.transcripts': JSON.stringify(transcripts)
  }
}
