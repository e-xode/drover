import { ref } from 'vue'

export function useSend({ readHold, reports, panes, shown, report }) {
  const sending = ref(false)

  async function read(tmuxName, wait) {
    try {
      return await readHold(tmuxName, wait)
    } catch (err) {
      console.error(err)
      return 'unread'
    }
  }

  async function submit(tmuxName, { still = () => true, known = false, wait } = {}) {
    const asked = shown()
    if (sending.value || !asked) {
      return false
    }
    sending.value = true
    report('')
    const pane = panes()[tmuxName]
    pane?.settle?.()
    const before = pane?.edits?.()
    const reported = reports(tmuxName)
    const held = await read(tmuxName, wait)
    sending.value = false
    if (held === 'waiting' || shown() !== asked || !still() || pane?.edits?.() !== before) {
      return false
    }
    if (held === 'unread' && (reported || known)) {
      report('prompt.unsent')
      return false
    }
    return Boolean(panes()[tmuxName]?.submit?.())
  }

  return { sending, submit }
}
