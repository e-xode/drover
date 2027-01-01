export function createDictation(invoke, openChannel) {
  let sheetNext = false
  const sheet = (language) => invoke('dictate', { language })

  async function heard(handsFree) {
    try {
      return await invoke('dictation_heard')
    } catch (err) {
      sheetNext = !handsFree && err?.code === 'dictation_failed'
      throw err
    }
  }

  return {
    forgetSheet: () => (sheetNext = false),
    async dictate(language, { recording = () => {}, dropped = () => {}, partial = () => {}, ending = () => {} } = {}, { handsFree = false, deaf = 0 } = {}) {
      if (sheetNext && !handsFree) {
        sheetNext = false
        return sheet(language)
      }
      const live = openChannel((message) => (message.ending ? ending() : partial(message.text)))
      const deafen = () => (live.onmessage = () => {})
      const state = await invoke('dictation_start', { language, live, ...(handsFree && { handsFree }), ...(deaf && { deaf }) })
      if (state === 'recording') {
        recording()
        return heard(handsFree).finally(deafen)
      }
      deafen()
      if (state === 'sheet') {
        if (handsFree) {
          throw Object.assign(new Error('dictation_failed'), { code: 'dictation_failed' })
        }
        return sheet(language)
      }
      dropped()
      return null
    },
    dictationStop: () => invoke('dictation_stop'),
    dictationCancel: () => invoke('dictation_cancel')
  }
}
