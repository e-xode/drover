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

  const reply = (ask) => async (tmuxName, action) => {
    const asked = now()
    const answer = await ask(tmuxName, action)
    if (action === 'take' && answer && exchange?.enteredAt <= asked && exchange.times.fetch === undefined) {
      tell(exchange, { turn: asked - exchange.enteredAt, fetch: now() - asked })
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
      return { ...made, play: () => made.play(() => tell(awaited, { wait: now() - ready })) }
    }
  })

  return { heard, submit, reply, voice, end }
}
