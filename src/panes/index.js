import TerminalPane from './TerminalPane.vue'
import { AGENTS } from '../shared/agents'

const PANES = Object.fromEntries([...AGENTS, 'bash'].map((kind) => [kind, TerminalPane]))

export function paneFor(tab) {
  return PANES[tab.kind] || TerminalPane
}
