const MICROPHONE_FAILURES = {
  dictation_denied: 'errors.microphone_denied',
  microphone_unavailable: 'errors.microphone_unavailable',
  dictation_unavailable: 'errors.dictation_unavailable'
}

export function checkFailureKey(error) {
  return MICROPHONE_FAILURES[error?.code] ?? ''
}

export function checkSpeakers({ listen, halt, sample, unchanged }) {
  let heard = false
  let cancelled = false
  let over = false
  let done = false
  let failure = null
  let open = () => {}
  let ended = Promise.resolve()
  const opened = new Promise((resolve) => (open = resolve))
  const hushVoice = () => sample.stop().catch((err) => console.error(err))
  const close = () => halt(false).catch((err) => console.error(err))

  function interrupted() {
    heard = true
    hushVoice()
  }

  function watch() {
    ended = listen({ ready: () => open(true), interrupted }, { watch: 'check' })
      .catch((err) => {
        console.error(err)
        failure = err
      })
      .then(() => {
        over = true
        open(false)
      })
  }

  function unopened() {
    if (heard) {
      return 'failed'
    }
    if (cancelled || !failure) {
      return ''
    }
    throw failure
  }

  async function outcome() {
    if (!(await opened)) {
      return unopened()
    }
    if (cancelled) {
      return ''
    }
    await sample.play()
    if (heard) {
      return 'failed'
    }
    const whole = !cancelled && !over && (await unchanged())
    return whole && !cancelled ? 'passed' : ''
  }

  async function run() {
    if (cancelled) {
      return ''
    }
    watch()
    try {
      return await outcome()
    } finally {
      if (!over && !cancelled) {
        await close()
      }
      await ended
      done = true
    }
  }

  function cancel() {
    if (cancelled || done) {
      return
    }
    cancelled = true
    open(false)
    close()
    hushVoice()
  }

  return { run, cancel }
}
