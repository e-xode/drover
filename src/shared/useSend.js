import { ref } from 'vue'

export function useSend({ readHold, panes, tabs, shown, report }) {
  const sending = ref(false)

  async function read(tmuxName) {
    try {
      return await readHold(tmuxName)
    } catch (err) {
      console.error(err)
      return 'unread'
    }
  }

  async function submit(tmuxName) {
    const asked = shown()
    if (sending.value || !asked) {
      return
    }
    sending.value = true
    report('')
    const reported = Boolean(tabs().find((item) => item.tmuxName === tmuxName)?.state)
    const held = await read(tmuxName)
    sending.value = false
    if (held === 'waiting' || shown() !== asked) {
      return
    }
    if (held === 'unread' && reported) {
      report('prompt.unsent')
    } else {
      panes()[tmuxName]?.submit?.()
    }
  }

  return { sending, submit }
}
