import { computed, onScopeDispose, ref, watch } from 'vue'
import { spokenText } from './spokenText'
import { spokenFailureKey } from './voiceOut'

export const TAKE_AGAIN_MS = [700, 2000]
export const SETTLE_MS = 500
const SPOKEN_KIND = 'claude'
const NOTICES = { reply_engine: 'setup', reply_tmux: 'tmux', reply_restart: 'restart' }
const RECHECKED = ['setup', 'restart']

const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

function lacksHook(listed) {
  return listed.engine !== 'ready' || !listed.replies || !listed.hooks.some((hook) => hook.agent === SPOKEN_KIND && hook.standing === 'installed')
}

export function useSpokenReplies({ free, shown, idOf, tabNamed, attached, speaker, reply, hooks, voice, hold, locale, phrases, report }) {
  const speaking = ref(false)
  const notice = ref('')
  let pending = null
  let utterance = null
  let preparing = false
  let playing = false
  let settling = null
  let takeTurn = 0
  let voiceTurn = 0
  let answered = false
  let silenceTold = false
  let askedSince = null
  let known = ''
  let orders = Promise.resolve()

  const armed = computed(() => {
    const name = free.awake.value
    return name && speaker() !== 'off' && tabNamed(name)?.kind === SPOKEN_KIND ? name : ''
  })
  const onScreen = computed(() => Boolean(armed.value) && shown() === idOf(armed.value))
  const held = computed(() => free.talking.value || free.transcribing.value || free.sending.value)

  function order(name, action) {
    const sent = orders.then(() => reply(name, action))
    orders = sent.catch(() => {})
    return sent
  }

  function failed(name, err) {
    console.error(err)
    if (armed.value !== name) {
      return
    }
    const told = NOTICES[err?.code]
    if (told) {
      notice.value = told
    } else {
      report(spokenFailureKey(err))
    }
  }

  function drop() {
    takeTurn += 1
    pending = null
    if (preparing) {
      voice.cancel().catch((err) => console.error(err))
    }
  }

  function hush() {
    drop()
    if (!speaking.value) {
      return
    }
    voiceTurn += 1
    speaking.value = false
    utterance.stop().catch((err) => console.error(err))
  }

  async function play(next, spokenBy) {
    const mine = (voiceTurn += 1)
    const release = hold()
    playing = true
    utterance = next
    speaking.value = true
    try {
      await free.closed()
      if (mine === voiceTurn) {
        await next.play()
      }
    } catch (err) {
      console.error(err)
      if (mine === voiceTurn) {
        report(spokenFailureKey(err, spokenBy))
      }
    }
    playing = false
    release()
    if (mine === voiceTurn) {
      speaking.value = false
    }
  }

  async function prepare(item) {
    preparing = true
    item.spokenBy = speaker()
    try {
      item.utterance = await voice.utterance(item.spokenBy, item.text, locale())
    } catch (err) {
      console.error(err)
      if (pending === item) {
        pending = null
        report(spokenFailureKey(err, item.spokenBy))
      }
    }
    preparing = false
  }

  async function attempt() {
    if (!pending || preparing || playing || settling || held.value || !onScreen.value) {
      return
    }
    const item = pending
    if (item.utterance) {
      pending = null
      await play(item.utterance, item.spokenBy)
    } else {
      await prepare(item)
    }
    await attempt()
  }

  function say(text, kind) {
    pending = { text, kind }
    attempt()
  }

  async function take(name) {
    const mine = (takeTurn += 1)
    const current = () => mine === takeTurn && armed.value === name
    let text = null
    for (const delay of [0, ...TAKE_AGAIN_MS]) {
      if (delay) {
        await pause(delay)
      }
      if (!current()) {
        return
      }
      try {
        text = await order(name, 'take')
      } catch (err) {
        failed(name, err)
        return
      }
      if (text) {
        break
      }
    }
    if (current()) {
      receive(text)
    }
  }

  function receive(text) {
    if (!text) {
      if (!answered && !silenceTold && !notice.value) {
        silenceTold = true
        notice.value = 'silent'
      }
      return
    }
    answered = true
    if (notice.value === 'silent') {
      notice.value = ''
    }
    const spoken = spokenText(text, phrases(locale()))
    if (spoken) {
      say(spoken, 'reply')
    }
  }

  async function arm(name) {
    try {
      await order(name, 'arm')
      const listed = await hooks()
      if (armed.value !== name) {
        return
      }
      if (lacksHook(listed)) {
        notice.value = 'setup'
      } else if (RECHECKED.includes(notice.value)) {
        notice.value = ''
      }
    } catch (err) {
      failed(name, err)
    }
  }

  function leave() {
    hush()
    notice.value = ''
    if (known) {
      order(known, 'off').catch((err) => console.error(err))
      known = ''
    }
  }

  function enter(name) {
    known = name
    answered = false
    silenceTold = false
    askedSince = null
    arm(name)
  }

  function ask(since, entering) {
    if (since === askedSince) {
      return
    }
    askedSince = since
    if (entering || onScreen.value) {
      takeTurn += 1
      say(phrases(locale()).waiting, 'waiting')
    }
  }

  watch(
    [armed, () => tabNamed(armed.value)?.state?.name ?? '', () => tabNamed(armed.value)?.state?.since ?? null],
    ([name, state, since], [before = '', was = '', wasSince = null]) => {
      const entering = name !== before
      if (entering) {
        leave()
        if (name) {
          enter(name)
        }
      }
      if (!name) {
        return
      }
      if (state === 'waiting') {
        ask(since, entering)
        return
      }
      if (pending?.kind === 'waiting' || state === 'working') {
        drop()
      }
      if (state === 'working' && was !== 'working' && !entering) {
        order(name, 'arm').catch((err) => failed(name, err))
      }
      if (state === 'done' && !entering && was && since !== wasSince && onScreen.value) {
        take(name)
      }
    },
    { immediate: true }
  )

  watch(
    () => [armed.value, Boolean(armed.value) && attached(armed.value)],
    ([name, on], [before, was]) => {
      if (name && name === before && on && !was) {
        arm(name)
      }
    }
  )

  watch(onScreen, (on) => {
    if (!on) {
      hush()
      return
    }
    if (RECHECKED.includes(notice.value)) {
      arm(armed.value)
    }
    attempt()
  })

  watch(speaker, hush)
  watch(free.turns, drop)
  watch(held, (on) => {
    clearTimeout(settling)
    settling = null
    if (!on) {
      settling = setTimeout(() => {
        settling = null
        attempt()
      }, SETTLE_MS)
    }
  })

  onScopeDispose(() => {
    clearTimeout(settling)
    leave()
  })

  return { speaking, notice, hush }
}
