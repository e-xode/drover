import { ECHO } from './echo'

export function createRoundTrip(note, now = () => performance.now()) {
  let exchange = null
  let transcribingSince = null

  function tell(told, times) {
    if (told === exchange) {
      Object.assign(told.times, times)
      note({ ...told.times })
    }
  }

  function begin(since) {
    exchange = { heardAt: now(), times: {} }
    tell(exchange, since === null ? {} : { transcription: exchange.heardAt - since })
  }

  function end() {
    transcribingSince = null
    if (exchange) {
      exchange = null
      note(null)
    }
  }

  const heard = (events) => ({
    ...events,
    transcribing(on) {
      if (on) {
        transcribingSince = now()
      }
      return events.transcribing(on)
    },
    sentence(text) {
      const since = transcribingSince
      transcribingSince = null
      const answer = events.sentence(text)
      if (answer !== ECHO && answer !== false) {
        begin(since)
      }
      return answer
    }
  })

  const submit = (send) => async (tmuxName, options) => {
    const asked = exchange
    const sent = await send(tmuxName, options)
    if (sent && asked) {
      asked.enteredAt = now()
      tell(asked, { enter: asked.enteredAt - asked.heardAt })
    }
    return sent
  }

  function countTry(timed, ended, asked) {
    if (ended === null || ended < timed.enteredAt || ended > asked) {
      return null
    }
    if (timed.ended !== ended) {
      Object.assign(timed, { ended, firstTake: asked, tries: 0 })
    }
    timed.tries += 1
    return ended
  }

  function fetched(timed, ended, asked) {
    if (ended === null) {
      return { turn: asked - timed.enteredAt, fetch: now() - asked }
    }
    const times = { turn: ended - timed.enteredAt, noticed: timed.firstTake - ended, fetch: now() - timed.firstTake }
    return timed.tries > 1 ? { ...times, tries: timed.tries } : times
  }

  const reply = (ask, doneAt = () => null) => async (tmuxName, action) => {
    const asked = now()
    const timed = action === 'take' && exchange?.enteredAt <= asked && exchange.times.fetch === undefined ? exchange : null
    const ended = timed && countTry(timed, doneAt(tmuxName), asked)
    const answer = await ask(tmuxName, action)
    if (answer && timed && timed.times.fetch === undefined) {
      tell(timed, fetched(timed, ended, asked))
    }
    return answer
  }

  function replyAwaited() {
    if (exchange?.times.fetch === undefined || exchange.voiced) {
      return null
    }
    exchange.voiced = true
    return exchange
  }

  const voice = (out) => ({
    cancel: () => out.cancel(),
    wake: () => out.wake(),
    async utterance(spokenBy, text, language) {
      const awaited = replyAwaited()
      const asked = now()
      const made = await out.utterance(spokenBy, text, language)
      if (!awaited) {
        return made
      }
      const ready = now()
      if (made.pieces) {
        tell(awaited, { sound: ready - asked, pieces: made.pieces })
      }
      return { ...made, play: (started, onSpeakers) => made.play(() => tell(awaited, { wait: now() - ready }), onSpeakers) }
    }
  })

  return { heard, submit, reply, voice, end }
}
