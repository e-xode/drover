import { nextTick } from 'vue'
import { holdReason } from './prompt'
import { within } from './within'

const STATE_READ_MS = 3000
const SHELL_KIND = 'bash'

export function createHoldRead({ machineId, tabs, refresh, status, reportedBefore }) {
  const tabNamed = (tmuxName) => tabs().find((item) => item.tmuxName === tmuxName)

  async function read(id, tmuxName) {
    await refresh(id)
    await nextTick()
    return holdReason(status(id), tabNamed(tmuxName))
  }

  return {
    async readHold(tmuxName) {
      if (tabNamed(tmuxName)?.kind === SHELL_KIND) {
        return ''
      }
      return within(read(machineId(), tmuxName), STATE_READ_MS, 'unread')
    },
    reports: (tmuxName) => Boolean(tabNamed(tmuxName)?.state) || reportedBefore(machineId(), tmuxName)
  }
}
