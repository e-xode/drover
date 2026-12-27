import TerminalPane from './TerminalPane.vue'

const PANES = {
  claude: TerminalPane,
  opencode: TerminalPane,
  bash: TerminalPane
}

export function paneFor(tab) {
  return PANES[tab.kind] || TerminalPane
}
