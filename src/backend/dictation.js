export function createDictation(invoke) {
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
    async dictate(language, { recording = () => {}, dropped = () => {} } = {}) {
      if (sheetNext) {
        sheetNext = false
        return sheet(language)
      }
      const state = await invoke('dictation_start', { language })
      if (state === 'recording') {
        recording()
        return heard()
      }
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
