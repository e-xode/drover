const SHOWN = ['working', 'waiting']
const SHELL_KIND = 'bash'

export function lineState(tab) {
  if (!tab || tab.kind === SHELL_KIND) {
    return null
  }
  return SHOWN.includes(tab.state?.name) ? tab.state.name : null
}
