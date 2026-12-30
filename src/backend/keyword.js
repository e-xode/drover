const failure = (code) => Object.assign(new Error(code), { code })

export function createKeyword(invoke, openChannel) {
  return {
    async keywordWatch(keyword, { ready = () => {} } = {}) {
      let end = null
      const ended = new Promise((resolve) => (end = resolve))
      const live = openChannel((message) => end(message.event))
      await invoke('keyword_start', { keyword, live })
      ready()
      const event = await ended
      live.onmessage = () => {}
      if (event.startsWith('keyword_')) {
        throw failure(event)
      }
      return event === 'heard'
    },
    keywordStop: (forget) => invoke('keyword_stop', { forget })
  }
}
