export function createDictation(invoke, openChannel) {
  let sheetNext = false
  const sheet = (language) => invoke('dictate', { language })

  async function heard() {
    try {
      return await invoke('dictation_heard')
    } catch (err) {
      sheetNext = err?.code === 'dictation_failed'
      throw err
    }
  }

  return {
    forgetSheet: () => (sheetNext = false),
    async dictate(language, { recording = () => {}, dropped = () => {}, partial = () => {}, ending = () => {} } = {}, limits = {}) {
      if (sheetNext) {
        sheetNext = false
        return sheet(language)
      }
      const live = openChannel((message) => (message.ending ? ending() : partial(message.text)))
      const detach = () => (live.onmessage = () => {})
      const state = await invoke('dictation_start', { language, live, ...limits })
      if (state === 'recording') {
        recording()
        return heard().finally(detach)
      }
      detach()
      if (state === 'sheet') {
        return sheet(language)
      }
      dropped()
      return null
    },
    dictationStop: () => invoke('dictation_stop'),
    dictationCancel: () => invoke('dictation_cancel')
  }
}
