export function focusTerminal(terminal, page = document) {
  const held = page.activeElement
  const typing = Boolean(held?.matches('input, textarea, select')) && !held.closest('.xterm')
  if (!typing && !page.querySelector('[role="dialog"]')) {
    terminal?.focus()
  }
}
