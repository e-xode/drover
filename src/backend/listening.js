const failure = (code) => Object.assign(new Error(code), { code })

function openSession() {
  let settle = null
  const session = { reason: null, asked: false, over: false }
  session.ended = new Promise((resolve) => (settle = resolve))
  session.end = (reason) => {
    session.reason ??= reason
    settle(session.reason)
  }
  return session
}

function hear(session, message, events) {
  const { transcribing = () => {}, hearing = () => {}, partial = () => {}, sentence = () => {}, failed = () => {}, watched = () => {}, interrupted = () => {} } = events
  if (session.reason !== null) {
    return
  }
  if (message.ended) {
    session.end(message.ended)
  } else if (message.failed) {
    failed(message.failed)
  } else if (message.watched !== undefined) {
    watched(message.watched)
  } else if (message.interrupted) {
    interrupted()
  } else if (message.sentence !== undefined) {
    sentence(message.sentence)
  } else if (message.transcribing !== undefined) {
    transcribing(message.transcribing)
  } else if (message.hearing !== undefined) {
    hearing(message.hearing)
  } else if (message.text !== undefined) {
    partial(message.text)
  }
}

export function createListening(invoke, openChannel) {
  let latest = null
  let unanswered = Promise.resolve()

  function holdBack(answer) {
    unanswered = Promise.all([unanswered, answer.catch(() => {})]).then(() => {})
    return answer
  }

  const sendStop = (over) => holdBack(invoke('listening_stop', { over }))

  async function start(session, request) {
    if (session.reason !== null) {
      return
    }
    await invoke('listening_start', request)
    if (latest.asked) {
      await sendStop(latest.over)
    }
  }

  function release(session) {
    if (!session.asked && latest === session) {
      sendStop(true).catch((err) => console.error(err))
    }
  }

  return {
    async listenFreely(language, events = {}, { watch, silence } = {}) {
      latest?.end('stopped')
      const session = (latest = openSession())
      const live = openChannel((message) => hear(session, message, events))
      let reason
      try {
        const request = { language, live, ...(watch && { watch }), ...(silence && { silence }) }
        await holdBack(unanswered.then(() => start(session, request)))
        if (session.reason === null) {
          events.ready?.()
        }
        reason = await session.ended
      } catch (err) {
        if (!session.asked) {
          throw err
        }
        console.error(err)
        reason = session.reason
      } finally {
        live.onmessage = () => {}
        release(session)
      }
      if (reason === 'stopped' || reason === 'left') {
        return reason
      }
      throw failure(reason)
    },
    listenFreelyStop(over) {
      if (latest) {
        latest.asked = true
        latest.over = Boolean(over)
        latest.end('stopped')
      }
      return sendStop(Boolean(over)).then(() => unanswered)
    },
    listenFreelyHush: (milliseconds) => invoke('listening_hush', { milliseconds: Math.ceil(milliseconds) })
  }
}
