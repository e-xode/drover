import { computed, onScopeDispose, ref, watch } from 'vue'
import { NO_INTERRUPTING, NO_OUTPUT, readingWay } from './interrupting'
import { spokenText } from './spokenText'
import { spokenFailureKey } from './voiceOut'
import { within } from './within'

export const TAKE_AGAIN_MS = [700, 2000, 4000]
export const SETTLE_MS = 500
export const WATCH_WAIT_MS = 1000
const LATE_ARM_MS = 2000
const SPOKEN_KIND = 'claude'
const NOTICES = { reply_engine: 'setup', reply_tmux: 'tmux', reply_restart: 'restart' }
const RECHECKED = ['setup', 'restart']
const CLEARED_BY_A_READING = ['silent', 'missed', 'setup']
const PASSING = ['timeout', 'link_lost', 'unreachable', 'engine_unreachable']

const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms))

function lacksHook(listed) {
  return listed.engine !== 'ready' || !listed.replies || !listed.hooks.some((hook) => hook.agent === SPOKEN_KIND && hook.standing === 'installed')
}

export function useSpokenReplies({ free, shown, idOf, tabNamed, attached, listed, selected, speaker, reply, hooks, voice, hold, locale, phrases, report, interrupting = () => NO_INTERRUPTING, output = async () => NO_OUTPUT, noted = () => {} }) {
  const speaking = ref(false)
  const notice = ref('')
  let pending = []
  let utterance = null
  let preparing = null
  let playing = false
  let settling = null
  let takeTurn = 0
  let voiceTurn = 0
  let epoch = 0
  let claudeTurn = 0
  let heardTurn = -1
  let taking = 0
  let takesAnswered = 0
  let refused = false
  let away = false
  let uncleared = false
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
  const chosen = computed(() => Boolean(armed.value) && selected() === idOf(armed.value))
  const withheld = () => free.transcribing.value || free.sending.value
  const held = computed(() => free.talking.value || withheld())

  async function send(name, action) {
    try {
      const answer = await reply(name, action)
      if (action === 'take') {
        takesAnswered += 1
      } else if (action === 'arm') {
        refused = false
      }
      return answer
    } catch (err) {
      if (NOTICES[err?.code] && armed.value === name) {
        refused = true
      }
      throw err
    }
  }

  function order(name, action, barred = () => false) {
    const sent = orders.then(() => (barred() ? null : send(name, action)))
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

  function stopRetrying() {
    takeTurn += 1
  }

  function unqueue(kind) {
    pending = pending.filter((item) => item.kind !== kind)
    if (preparing?.kind === kind) {
      voice.cancel().catch((err) => console.error(err))
    }
  }

  function forget() {
    epoch += 1
    stopRetrying()
    unqueue('reply')
    unqueue('waiting')
  }

  function hush() {
    forget()
    if (!speaking.value) {
      return
    }
    voiceTurn += 1
    speaking.value = false
    utterance.stop().catch((err) => console.error(err))
  }

  async function watchOver(spokenBy, text, still, onSpeakers) {
    try {
      const heardOn = await output()
      const way = readingWay(interrupting(), spokenBy, heardOn)
      if (!way || !still()) {
        return
      }
      if (way === 'watch') {
        onSpeakers(heardOn.kind === 'speakers')
        if (!(await free.overhear(hush, text))) {
          onSpeakers(false)
        }
      } else {
        noted({ why: 'unchecked' })
      }
    } catch (err) {
      console.error(err)
      noted({ why: 'closed' })
    }
  }

  async function play(next, spokenBy, text) {
    const mine = (voiceTurn += 1)
    const release = hold()
    let reading = true
    let onSpeakers = false
    playing = true
    utterance = next
    speaking.value = true
    try {
      await free.closed()
      if (mine === voiceTurn && interrupting().on) {
        const still = () => reading && mine === voiceTurn
        await within(watchOver(spokenBy, text, still, (watched) => (onSpeakers = watched)), WATCH_WAIT_MS)
      }
      if (mine === voiceTurn) {
        await next.play(undefined, onSpeakers)
      }
    } catch (err) {
      console.error(err)
      if (mine === voiceTurn) {
        report(spokenFailureKey(err, spokenBy))
      }
    }
    reading = false
    free.unwatch()
    playing = false
    release()
    if (mine === voiceTurn) {
      speaking.value = false
    }
  }

  async function prepare(item) {
    preparing = item
    item.spokenBy = speaker()
    try {
      item.utterance = await voice.utterance(item.spokenBy, item.text, locale())
    } catch (err) {
      console.error(err)
      if (pending.includes(item)) {
        pending = pending.filter((other) => other !== item)
        report(spokenFailureKey(err, item.spokenBy))
      }
    }
    preparing = null
  }

  async function attempt() {
    const item = pending[0]
    if (!item || preparing || playing || withheld() || !onScreen.value) {
      return
    }
    if (!item.utterance) {
      await prepare(item)
    } else if (settling || free.talking.value) {
      return
    } else {
      pending = pending.slice(1)
      await play(item.utterance, item.spokenBy, item.text)
    }
    await attempt()
  }

  function say(text, kind) {
    const others = pending.filter((item) => item.kind !== kind)
    const item = { text, kind }
    pending = kind === 'reply' ? [item, ...others] : [...others, item]
    attempt()
  }

  function keptSince(name) {
    const asked = epoch
    return () => asked === epoch && armed.value === name
  }

  function takeInTurn(name, barred) {
    taking += 1
    return order(name, 'take', barred).finally(() => (taking -= 1))
  }

  function rearm(name, barred) {
    return order(name, 'arm', barred).then(() => {
      uncleared = false
    })
  }

  function emptiedSinceAsked() {
    const askedAt = Date.now()
    const answeredThen = takesAnswered
    return () => Date.now() - askedAt > LATE_ARM_MS && takesAnswered > answeredThen
  }

  async function take(name) {
    const mine = (takeTurn += 1)
    const askedFor = claudeTurn
    const kept = keptSince(name)
    const retrying = () => mine === takeTurn && kept()
    let failure = null
    for (const delay of [0, ...TAKE_AGAIN_MS]) {
      if (delay) {
        await pause(delay)
      }
      if (!retrying()) {
        return
      }
      try {
        const text = await takeInTurn(name)
        failure = null
        if (text) {
          if (kept()) {
            receive(text, askedFor)
          }
          return
        }
      } catch (err) {
        if (!PASSING.includes(err?.code)) {
          failed(name, err)
          return
        }
        console.error(err)
        failure = err
      }
    }
    if (!retrying()) {
      return
    }
    if (failure) {
      failed(name, failure)
    } else {
      missed(askedFor)
    }
  }

  async function recover(name, askedFor) {
    const kept = keptSince(name)
    try {
      const text = await takeInTurn(name, () => uncleared)
      if (text && kept()) {
        receive(text, askedFor)
      }
    } catch (err) {
      console.error(err)
    }
  }

  function startTurn(name) {
    claudeTurn += 1
    stopRetrying()
    if (onScreen.value) {
      recover(name, claudeTurn - 1)
    }
    rearm(name, emptiedSinceAsked()).catch((err) => failed(name, err))
  }

  function supersede(name) {
    heardTurn = claudeTurn
    return rearm(name, emptiedSinceAsked()).catch((err) => {
      uncleared = true
      failed(name, err)
    })
  }

  function armAgain(name) {
    taking += 1
    rearm(name)
      .catch((err) => console.error(err))
      .finally(() => (taking -= 1))
  }

  function lookWhileWorking(name) {
    const readable = onScreen.value && globalThis.document?.visibilityState !== 'hidden' && !refused
    if (!readable || taking) {
      return
    }
    if (uncleared) {
      armAgain(name)
    } else {
      recover(name, claudeTurn)
    }
  }

  function missed(askedFor) {
    if (heardTurn >= askedFor) {
      return
    }
    if (answered) {
      notice.value ||= 'missed'
    } else if (!silenceTold && !notice.value) {
      silenceTold = true
      notice.value = 'silent'
    }
  }

  function receive(text, askedFor) {
    heardTurn = Math.max(heardTurn, askedFor)
    answered = true
    if (CLEARED_BY_A_READING.includes(notice.value)) {
      notice.value = ''
    }
    const spoken = spokenText(text, phrases(locale()))
    if (spoken) {
      say(spoken, 'reply')
    }
  }

  async function arm(name) {
    try {
      await rearm(name)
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
    claudeTurn = 0
    heardTurn = -1
    away = false
    uncleared = false
    refused = false
    arm(name)
  }

  function ask(since, entering) {
    if (since === askedSince) {
      return
    }
    askedSince = since
    if (entering || onScreen.value) {
      stopRetrying()
      say(phrases(locale()).waiting, 'waiting')
    }
  }

  watch(
    [armed, () => tabNamed(armed.value)?.state?.name ?? '', () => tabNamed(armed.value)?.state?.since ?? null, listed],
    ([name, state, since, listing], [before = '', was = '', wasSince = null, wasListing]) => {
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
      unqueue('waiting')
      if (state === 'working' && !entering) {
        if (was !== 'working' || since !== wasSince) {
          startTurn(name)
        } else if (listing !== wasListing && listing?.state === 'ok') {
          lookWhileWorking(name)
        }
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
    if (away) {
      away = false
      supersede(armed.value)
    }
    if (RECHECKED.includes(notice.value)) {
      arm(armed.value)
    }
    attempt()
  })

  watch(chosen, (on) => {
    if (!on) {
      away = Boolean(armed.value)
    }
  })

  watch(speaker, hush)
  watch(free.turns, () => {
    forget()
    if (armed.value) {
      supersede(armed.value)
    }
  })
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
