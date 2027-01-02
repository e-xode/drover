import { reactive } from 'vue'
import { backend } from '../backend'
import { wordFor } from '../i18n'
import { readCollapsed, writeCollapsed } from '../shared/collapsed'
import { readDictationLanguage, writeDictationLanguage } from '../shared/dictationLanguage'
import { readDictationLimits, writeDictationLimits } from '../shared/dictationLimits'
import { NO_OUTPUT, readInterrupting, writeInterrupting } from '../shared/interrupting'
import { forgetFormerListening } from '../shared/listeningAsked'
import { readDictateShortcut, writeDictateShortcut } from '../shared/shortcuts'
import { NO_SPEECH, NO_VOICE } from '../shared/voice'
import { normalizeError } from '../shared/errors'
import { hiddenKey, isHidden, readHidden, writeHidden } from '../shared/hidden'
import { IMPORT_KEY, PASSWORD, keySource, signInOf } from '../shared/keys'
import { isSkipRemembered, readKeySkipped, writeKeySkipped } from '../shared/keySkipped'
import { GRACE_MS, mayPass, retriesAlone, retryDelay } from '../shared/link'
import { selectionKey } from '../shared/names'
import { arrivals, currentNotice, isSameTab, readNoticeSettings, standing, tabStamps, writeNoticeSettings } from '../shared/notices'
import { inOrder } from '../shared/order'
import { draftId, keepDraft } from '../shared/prompt'
import { readQuiet, writeQuiet } from '../shared/quiet'
import { readSeen, seenKey, writeSeen } from '../shared/seen'
import { listsEngineTabs, withKnownEngineTabs } from '../shared/sessions'
import { DEFAULT_SETTINGS } from '../shared/settings'
import { sharedOnto } from '../shared/sharing'
import { readSoundSettings, writeSoundSettings } from '../shared/sounds'
import { customOf, shippedAppearance } from '../shared/theme'
import { transcripts } from '../shared/transcripts'
import { CUSTOM, DEFAULT_THEME } from '../shared/themes'

const POLL_INTERVAL_MS = 5000
const REPORT_GAP_MS = 1000
const AWAY_GAP_MS = 15000
const SEEN_ONCE = ['done', 'failed']
const DEFAULT_COLS = 120
const DEFAULT_ROWS = 32

export const fleet = reactive({
  ready: false,
  startupError: null,
  settings: DEFAULT_SETTINGS,
  appearance: shippedAppearance(DEFAULT_THEME),
  key: { state: 'missing', publicKey: null, needsPassphrase: false, storage: '', installCommand: null, canImport: false, deviceLock: false, movesToDeviceLock: false, moveFailed: false, keepsPasswords: false, system: 'desktop' },
  keyError: null,
  keyRefusal: null,
  keySkipped: false,
  machines: [],
  sessions: {},
  status: {},
  engine: {},
  windows: {},
  selection: null,
  activeTab: {},
  seen: readSeen(),
  collapsed: readCollapsed(),
  hidden: readHidden(),
  peeked: [],
  quiet: readQuiet(),
  noticeSettings: readNoticeSettings(),
  sounds: readSoundSettings(),
  dictationLanguage: readDictationLanguage(),
  dictationLimits: readDictationLimits(),
  interrupting: readInterrupting(),
  output: NO_OUTPUT,
  lastReading: null,
  lastTimes: null,
  shortcut: readDictateShortcut(),
  voice: NO_VOICE,
  speech: NO_SPEECH,
  speechDevice: false,
  notices: [],
  resumes: 0,
  leftAt: 0
})

let pollTimer = null
let stopWatchingReturns = null

export function createFleetActions(api = backend, state = fleet, storage = undefined, clock = Date.now) {
  const retries = {}
  const pendingOrder = {}
  const pendingTabs = {}
  const pendingHidden = {}
  const handedOver = new Set()
  const writing = {}
  const listing = {}
  const listingNext = {}
  const reconnecting = {}
  const installing = {}
  const updatingForHooks = new Set()
  const stamps = {}
  const reporting = new Set()
  const reportTimers = {}
  const reportReads = {}
  const graces = {}
  const holds = new Set()
  let arrangement = 0
  let behind = false

  function placed(machineId, sessions) {
    const names = pendingOrder[machineId]
    const ordered = names ? inOrder(sessions, names, 'name') : sessions
    return ordered.map((session) => {
      const tabs = pendingTabs[selectionKey(machineId, session.name)]
      const arranged = tabs ? { ...session, tabs: inOrder(session.tabs, tabs, 'tmuxName') } : session
      const hidden = shownHidden(machineId, session)
      return hidden === Boolean(session.hidden) ? arranged : { ...arranged, hidden }
    })
  }

  function shownHidden(machineId, session) {
    const write = pendingHidden[selectionKey(machineId, session.name)]
    if (write) {
      return write.hidden
    }
    return Boolean(session.hidden) || state.hidden.includes(hiddenKey(machineId, session.name))
  }

  function inTurn(machineId, write) {
    const turn = (writing[machineId] || Promise.resolve()).then(write)
    writing[machineId] = turn.catch((error) => console.error(error))
    return turn
  }

  function stateReported(machineId) {
    if (reportTimers[machineId]) {
      return
    }
    const wait = Math.max(0, (reportReads[machineId] ?? -Infinity) + REPORT_GAP_MS - clock())
    reportTimers[machineId] = setTimeout(() => {
      delete reportTimers[machineId]
      reportReads[machineId] = clock()
      const known = state.machines.some((machine) => machine.id === machineId)
      if (known && !windowHidden() && asksAlone(machineId, clock())) {
        refreshSessions(machineId).catch((error) => console.error(error))
      }
    }, wait)
  }

  function refreshSessions(machineId) {
    if (!listing[machineId]) {
      listing[machineId] = listSessions(machineId).finally(() => {
        delete listing[machineId]
      })
      return listing[machineId]
    }
    listingNext[machineId] ||= listing[machineId].then(() => {
      delete listingNext[machineId]
      return refreshSessions(machineId)
    })
    return listingNext[machineId]
  }

  async function listSessions(machineId) {
    if (!state.status[machineId] || state.status[machineId].state === 'idle') {
      state.status[machineId] = { state: 'loading', error: null }
    }
    try {
      const listed = await api.sessionsList(machineId)
      showListing(machineId, listed)
      delete retries[machineId]
      if (listed.machinesChanged) {
        await followShared()
      }
    } catch (error) {
      showFailure(machineId, normalizeError(error))
      waitLonger(machineId)
    }
    reconcileSelection()
  }

  function startGrace(machineId) {
    if (graces[machineId] || state.status[machineId].settled) {
      return
    }
    graces[machineId] = setTimeout(() => {
      delete graces[machineId]
      const status = state.status[machineId]
      if (mayPass(status?.error?.code)) {
        status.settled = true
      }
    }, GRACE_MS)
  }

  function endGrace(machineId) {
    clearTimeout(graces[machineId])
    delete graces[machineId]
  }

  function restartGrace(machineId) {
    endGrace(machineId)
    delete state.status[machineId].settled
    startGrace(machineId)
  }

  function carried(machineId) {
    return state.status[machineId]?.settled ? { settled: true } : {}
  }

  function showError(machineId, failure) {
    if (!mayPass(failure.code)) {
      endGrace(machineId)
      state.status[machineId] = { state: 'error', error: failure }
      return
    }
    state.status[machineId] = { state: 'error', error: failure, ...carried(machineId) }
    startGrace(machineId)
  }

  function showFailure(machineId, failure) {
    if (failure.code !== 'machine_busy') {
      showError(machineId, failure)
      return
    }
    endGrace(machineId)
    const { needs, outdated } = state.status[machineId] || {}
    state.status[machineId] = { state: 'busy', error: null, needs, outdated: Boolean(outdated) }
  }

  function waitLonger(machineId) {
    if (clock() < retries[machineId]?.from) {
      return
    }
    const failures = (retries[machineId]?.failures || 0) + 1
    retries[machineId] = { failures, from: clock() + retryDelay(failures) - POLL_INTERVAL_MS / 2 }
  }

  function isDue(machineId, now) {
    return !listing[machineId] && asksAlone(machineId, now)
  }

  function asksAlone(machineId, now) {
    const status = state.status[machineId]
    return !replacesEngine(machineId) && (status?.state === 'ok' || (retriesAlone(status) && now >= (retries[machineId]?.from || 0)))
  }

  function replacesEngine(machineId) {
    return Boolean(installing[machineId]) || updatingForHooks.has(machineId)
  }

  function linkLost(machineId) {
    if (['ok', 'busy'].includes(state.status[machineId]?.state)) {
      showError(machineId, { code: 'link_lost', message: '' })
    }
  }

  async function followShared() {
    behind = true
    if (holds.size) {
      return
    }
    behind = false
    const seen = arrangement
    try {
      const listed = await api.machinesList()
      if (seen !== arrangement || holds.size) {
        await followShared()
        return
      }
      state.machines = sharedOnto(state.machines, listed)
    } catch (error) {
      behind = true
      console.error(error)
    }
  }

  async function holdMachines(reason, held) {
    if (held) {
      holds.add(reason)
      return
    }
    if (holds.delete(reason) && !holds.size && behind) {
      await followShared()
    }
  }

  function showListing(machineId, { sessions, engine, outdated, lacksNames, unsaved, windowsBuild, sharingFailure }) {
    if (sharingFailure) {
      console.error(sharingFailure)
    }
    const refusal = engine && normalizeError(engine)
    const shown = listsEngineTabs(refusal) ? sessions : withKnownEngineTabs(sessions, state.sessions[machineId] || [])
    state.sessions[machineId] = placed(machineId, shown)
    noteReporting(machineId, sessions)
    endGrace(machineId)
    state.status[machineId] = { state: 'ok', error: null, needs: refusal, outdated: Boolean(outdated), unsaved: Boolean(unsaved), ...(lacksNames && { lacksNames: true }) }
    if (!refusal) {
      state.windows[machineId] = Number.isInteger(windowsBuild)
      if (!outdated && !lacksNames) {
        forgetInstallError(machineId)
      }
      forgetSeen(machineId, sessions)
      forgetHidden(machineId, sessions)
      announce(machineId, sessions)
    }
    settlePeeked(machineId)
    if (listsEngineTabs(refusal)) {
      handOverHidden(machineId, sessions)
    }
  }

  function noteReporting(machineId, sessions) {
    sessions.flatMap((session) => session.tabs.filter((tab) => tab.state)).forEach((tab) => reporting.add(seenKey(machineId, tab.tmuxName)))
  }

  function reportsStates(machineId, tmuxName) {
    return reporting.has(seenKey(machineId, tmuxName))
  }

  function renameReporting(machineId, session, name) {
    const before = seenKey(machineId, `drv_${session}_`)
    const moved = [...reporting].filter((key) => key.startsWith(before))
    moved.forEach((key) => reporting.add(seenKey(machineId, `drv_${name}_`) + key.slice(before.length)))
  }

  function announce(machineId, sessions) {
    const arrived = arrivals(stamps[machineId], machineId, sessions)
    stamps[machineId] = tabStamps(sessions)
    if (standing(state, arrived).length > 0) {
      state.notices = standing(state, [...state.notices.filter((item) => !arrived.some((other) => isSameTab(item, other))), ...arrived])
    }
  }

  function dropNotices(machineId, session) {
    const others = state.notices.filter((item) => item.machineId !== machineId || item.session !== session)
    if (others.length < state.notices.length) {
      state.notices = others
    }
  }

  function closeNotice() {
    state.notices = []
  }

  function openNotice() {
    const target = currentNotice(state)?.target
    closeNotice()
    if (!target) {
      return false
    }
    fold(target.machineId, false)
    select(target.machineId, target.session)
    selectTab(target.machineId, target.session, target.tmuxName)
    return true
  }

  function setNotices(change) {
    state.noticeSettings = { ...state.noticeSettings, ...change }
    writeNoticeSettings(state.noticeSettings, storage)
  }

  function setSounds(change) {
    state.sounds = { ...state.sounds, ...change }
    writeSoundSettings(state.sounds, storage)
  }

  function setDictationLanguage(language) {
    state.dictationLanguage = language
    writeDictationLanguage(language, storage)
  }

  function setDictationLimits(change) {
    state.dictationLimits = { ...state.dictationLimits, ...change }
    writeDictationLimits(state.dictationLimits, storage)
  }

  function keepInterrupting(change) {
    state.interrupting = { ...state.interrupting, ...change }
    writeInterrupting(state.interrupting, storage)
  }

  function setInterrupting(on) {
    keepInterrupting({ on })
  }

  function keepCheck(key, result) {
    keepInterrupting({ checks: { ...state.interrupting.checks, [key]: result } })
  }

  function noteReading(outcome) {
    state.lastReading = outcome
  }

  function noteTimes(times) {
    state.lastTimes = times
  }

  async function readOutput() {
    state.output = await api.voiceOutput()
    return state.output
  }

  function setShortcut(combo) {
    state.shortcut = combo
    writeDictateShortcut(combo, storage)
  }

  async function readVoice() {
    state.voice = await api.voiceGet()
  }

  async function changeVoice(call) {
    try {
      state.voice = await call()
    } catch (error) {
      await readVoice().catch((failure) => console.error(failure))
      throw error
    }
  }

  const chooseTranscriber = (transcriber) => changeVoice(() => api.voiceChoose(transcriber))
  const setVoiceAddress = (server) => changeVoice(() => api.voiceAddress(server))
  const setVoiceKey = (key, address) => changeVoice(() => api.voiceKey(key, address))
  const testVoice = () => changeVoice(() => api.voiceTest())

  async function readSpeech() {
    state.speech = await api.speechGet()
  }

  async function readSpeechDevice() {
    state.speechDevice = state.speech.choices.includes('device') && (await api.speechDevice())
  }

  async function changeSpeech(call) {
    try {
      state.speech = await call()
    } catch (error) {
      await readSpeech().catch((failure) => console.error(failure))
      throw error
    }
  }

  const chooseSpeech = (voice) => changeSpeech(() => api.speechChoose(voice))
  const setSpeechAddress = (server) => changeSpeech(() => api.speechAddress(server))
  const setSpeechKey = (key, address) => changeSpeech(() => api.speechKey(key, address))
  const testSpeech = () => changeSpeech(() => api.speechTest())

  function setQuiet(machineId, quiet) {
    if (state.quiet.includes(machineId) === quiet) {
      return
    }
    const others = state.quiet.filter((id) => id !== machineId)
    state.quiet = quiet ? [...others, machineId] : others
    writeQuiet(state.quiet, storage)
  }

  function renameStamps(machineId, session, name) {
    const before = `drv_${session}_`
    const renamed = [...(stamps[machineId] || [])].map(([tab, stamp]) => [tab.startsWith(before) ? `drv_${name}_${tab.slice(before.length)}` : tab, stamp])
    stamps[machineId] = new Map(renamed)
  }

  function keepSeen(kept) {
    const stale = Object.keys(state.seen).filter((key) => !kept(key))
    if (stale.length === 0) {
      return
    }
    stale.forEach((key) => delete state.seen[key])
    writeSeen(state.seen, storage)
  }

  function forgetSeen(machineId, sessions) {
    if (renaming) {
      return
    }
    const finished = new Map(
      sessions.flatMap((session) => session.tabs.filter((tab) => SEEN_ONCE.includes(tab.state?.name)).map((tab) => [seenKey(machineId, tab.tmuxName), tab.state.since]))
    )
    keepSeen((key) => !key.startsWith(seenKey(machineId, '')) || finished.get(key) === state.seen[key])
  }

  function markSeen(machineId, tab) {
    const key = seenKey(machineId, tab.tmuxName)
    if (!SEEN_ONCE.includes(tab.state?.name) || state.seen[key] === tab.state.since) {
      return
    }
    state.seen[key] = tab.state.since
    writeSeen(state.seen, storage)
  }

  function renameSeen(machineId, session, name) {
    const before = seenKey(machineId, `drv_${session}_`)
    const moved = Object.keys(state.seen).filter((key) => key.startsWith(before))
    if (moved.length === 0) {
      return
    }
    moved.forEach((key) => {
      state.seen[seenKey(machineId, `drv_${name}_`) + key.slice(before.length)] = state.seen[key]
      delete state.seen[key]
    })
    writeSeen(state.seen, storage)
  }

  function keepHidden(keys) {
    if (keys.length === state.hidden.length && keys.every((key, index) => key === state.hidden[index])) {
      return
    }
    state.hidden = keys
    writeHidden(keys, storage)
  }

  function forgetHidden(machineId, sessions) {
    if (renaming) {
      return
    }
    const listed = new Set(sessions.map((session) => hiddenKey(machineId, session.name)))
    keepHidden(state.hidden.filter((key) => !key.startsWith(hiddenKey(machineId, '')) || listed.has(key)))
  }

  function forgetHiddenOf(machineId) {
    keepHidden(state.hidden.filter((key) => !key.startsWith(hiddenKey(machineId, ''))))
  }

  function forgetHiddenHere(machineId, session) {
    const key = hiddenKey(machineId, session)
    keepHidden(state.hidden.filter((item) => item !== key))
  }

  function renameHidden(machineId, session, name) {
    const before = hiddenKey(machineId, session)
    keepHidden(state.hidden.map((key) => (key === before ? hiddenKey(machineId, name) : key)))
  }

  function handOverHidden(machineId, sessions) {
    if (renaming) {
      return
    }
    sessions.forEach((session) => {
      const key = hiddenKey(machineId, session.name)
      if (!state.hidden.includes(key)) {
        return
      }
      if (session.hidden) {
        forgetHiddenHere(machineId, session.name)
      } else if (!handedOver.has(key)) {
        handedOver.add(key)
        hide(machineId, session.name).catch((error) => console.error(error))
      }
    })
  }

  function showHidden(machineId) {
    state.sessions[machineId] = placed(machineId, state.sessions[machineId] || [])
    settlePeeked(machineId)
  }

  function settlePeeked(machineId) {
    if (state.peeked.includes(machineId) && !state.sessions[machineId]?.some((session) => session.hidden)) {
      peek(machineId, false)
    }
  }

  async function setHidden(machineId, session, hidden) {
    const key = selectionKey(machineId, session)
    const previous = isHidden(state, machineId, session)
    const write = { hidden }
    pendingHidden[key] = write
    showHidden(machineId)
    try {
      await inTurn(machineId, () => api.sessionHide(machineId, session, hidden))
    } catch (error) {
      if (pendingHidden[key] === write) {
        pendingHidden[key] = { hidden: previous }
        showHidden(machineId)
        delete pendingHidden[key]
      }
      throw error
    }
    forgetHiddenHere(machineId, session)
    await refreshSessions(machineId)
    if (pendingHidden[key] === write) {
      delete pendingHidden[key]
    }
  }

  function hide(machineId, session) {
    return setHidden(machineId, session, true)
  }

  function unhide(machineId, session) {
    return setHidden(machineId, session, false)
  }

  function peek(machineId, open) {
    const others = state.peeked.filter((id) => id !== machineId)
    state.peeked = open ? [...others, machineId] : others
  }

  function forgetInstallError(machineId) {
    if (state.engine[machineId] && !state.engine[machineId].installing) {
      delete state.engine[machineId]
    }
  }

  let renaming = false

  function reconcileSelection() {
    if (!state.selection || renaming) {
      return
    }
    const { machineId, session } = state.selection
    const machineKnown = state.machines.some((machine) => machine.id === machineId)
    const status = state.status[machineId]
    const listed = (state.sessions[machineId] || []).find((item) => item.name === session)
    if (!machineKnown || (status?.state === 'ok' && !listed)) {
      state.selection = null
      return
    }
    if (listed) {
      const key = selectionKey(machineId, session)
      if (!listed.tabs.some((tab) => tab.tmuxName === state.activeTab[key])) {
        state.activeTab[key] = listed.tabs[0]?.tmuxName
      }
    }
  }

  async function listMachines() {
    state.machines = await api.machinesList()
  }

  async function hasNoMachine() {
    try {
      return (await api.machinesList()).length === 0
    } catch (error) {
      console.error(error)
      return false
    }
  }

  function refreshEveryMachine() {
    return Promise.all(state.machines.map((machine) => refreshSessions(machine.id)))
  }

  async function loadMachines() {
    await listMachines()
    await refreshEveryMachine()
  }

  function choiceCovers() {
    return readKeySkipped(storage) && (Boolean(state.keyError) || isSkipRemembered(state.key.state))
  }

  function adoptKey(key) {
    wordFor(key.system)
    state.key = key
    state.keyError = null
    if (key.state === 'ready') {
      writeKeySkipped(false, storage)
    }
    state.keySkipped ||= choiceCovers()
  }

  async function readKey() {
    try {
      adoptKey(await api.keyStatus())
    } catch (error) {
      state.keyError = normalizeError(error)
      throw error
    }
  }

  function fold(machineId, folded) {
    const others = state.collapsed.filter((id) => id !== machineId)
    state.collapsed = folded ? [...others, machineId] : others
    writeCollapsed(state.collapsed, storage)
  }

  async function setLanguage(language) {
    state.settings = await api.settingsLanguage(language)
  }

  let appearanceRead = false

  function showAppearance(appearance) {
    if (!appearanceRead || JSON.stringify(appearance) !== JSON.stringify(state.appearance)) {
      state.appearance = appearance
    }
    appearanceRead = true
  }

  async function readAppearance() {
    const [settings, appearance] = await Promise.all([api.settingsGet(), api.themeGet()])
    state.settings = settings
    showAppearance(appearance)
  }

  function startsCustom(name, origin) {
    return name === CUSTOM && Boolean(origin) && !state.settings.customTheme
  }

  async function chooseTheme(name, origin = '') {
    const chosen = startsCustom(name, origin) ? api.themeCustomize(customOf(shippedAppearance(origin))) : api.themeChoose(name)
    showAppearance(await chosen)
    state.settings = await api.settingsGet()
  }

  async function customizeTheme(custom) {
    showAppearance(await api.themeCustomize(custom))
    state.settings = await api.settingsGet()
  }

  async function approveAtStart() {
    if (state.key.state !== 'locked' || !state.key.deviceLock || state.key.needsPassphrase) {
      return
    }
    try {
      adoptKey(await api.keyUnlock(null))
    } catch (error) {
      console.error(error)
    }
  }

  function passesKeyGate() {
    return state.key.state === 'ready' || state.keySkipped
  }

  async function readKeyAtStart() {
    try {
      await readKey()
    } catch (error) {
      if (!readKeySkipped(storage)) {
        throw error
      }
      console.error(error)
    }
  }

  async function start() {
    let keyAsked = false
    forgetFormerListening(storage)
    transcripts.purge()
    readVoice().catch((error) => console.error(error))
    readSpeech().catch((error) => console.error(error))
    try {
      await readAppearance()
      keyAsked = true
      await readKeyAtStart()
      await approveAtStart()
      state.startupError = null
      state.keySkipped = choiceCovers()
      if (passesKeyGate()) {
        await listMachines()
        state.ready = true
        await refreshEveryMachine()
      }
    } catch (error) {
      state.startupError = normalizeError(error)
      if (!keyAsked) {
        state.keyError = null
      }
    }
    state.ready = true
  }

  async function reloadMachines() {
    try {
      await loadMachines()
    } catch (error) {
      console.error(error)
      state.startupError = normalizeError(error)
    }
  }

  async function skipKey() {
    if (state.keyError || isSkipRemembered(state.key.state)) {
      writeKeySkipped(true, storage)
    }
    state.keySkipped = true
    state.startupError = null
    await reloadMachines()
  }

  async function refreshKey() {
    await readKey()
    if (state.key.state === 'ready') {
      await reloadMachines()
    }
  }

  async function createKey(passphrase, replaceUnreadable = false) {
    adoptKey(await api.keyCreate(passphrase, replaceUnreadable))
    writeKeySkipped(false, storage)
    await reloadMachines()
  }

  async function unlockKey(passphrase) {
    adoptKey(await api.keyUnlock(passphrase))
    await reloadMachines()
  }

  async function stillInState(expected) {
    await readKey()
    return state.key.state === expected
  }

  async function showBehindGate(refusal, gated) {
    if (gated && passesKeyGate()) {
      state.keyRefusal = refusal
      await reloadMachines()
    }
  }

  function dismissKeyRefusal() {
    state.keyRefusal = null
  }

  async function importKey(request, expected = '') {
    const gated = !passesKeyGate()
    if (expected && !(await stillInState(expected))) {
      const refusal = { code: 'key_exists', message: 'the key changed since it was shown' }
      await showBehindGate(refusal, gated)
      throw refusal
    }
    adoptKey(await api.keyImport(request))
    writeKeySkipped(false, storage)
    Object.keys(graces).forEach(endGrace)
    state.status = {}
    await reloadMachines()
  }

  async function addMachine(form, hostKey) {
    const machine = await api.machineAdd({ ...form, hostKey })
    state.machines.push(machine)
    await refreshSessions(machine.id)
    return machine
  }

  async function addLocalMachine(label) {
    const machine = await api.machineAddLocal(label)
    state.machines.push(machine)
    await refreshSessions(machine.id)
    return machine
  }

  async function localAvailable() {
    try {
      return await api.localAvailable()
    } catch (error) {
      console.error(error)
      return false
    }
  }

  async function removeMachine(machineId) {
    await api.machineRemove(machineId)
    state.machines = state.machines.filter((machine) => machine.id !== machineId)
    delete state.sessions[machineId]
    delete state.status[machineId]
    delete state.engine[machineId]
    delete retries[machineId]
    endGrace(machineId)
    keepSeen((key) => !key.startsWith(seenKey(machineId, '')))
    forgetHiddenOf(machineId)
    settlePeeked(machineId)
    setQuiet(machineId, false)
    delete stamps[machineId]
    reconcileSelection()
  }

  function replaceMachine(updated) {
    arrangement += 1
    state.machines = state.machines.map((machine) => (machine.id === updated.id ? updated : machine))
  }

  async function trustHostKey(machineId, hostKey) {
    replaceMachine(await api.machineTrustHostKey(machineId, hostKey))
    await refreshSessions(machineId)
  }

  async function retry(machineId) {
    state.status[machineId] = { state: 'loading', error: state.status[machineId]?.error || null, ...carried(machineId) }
    delete retries[machineId]
    try {
      await api.machineReconnect(machineId)
    } catch (error) {
      console.error(error)
      showError(machineId, normalizeError(error))
      return
    }
    await refreshSessions(machineId)
  }

  function reconnect(machineId) {
    reconnecting[machineId] ||= retry(machineId).finally(() => {
      delete reconnecting[machineId]
    })
    return reconnecting[machineId]
  }

  function looksAgainAt(machine) {
    const status = state.status[machine.id]
    if (machine.local || replacesEngine(machine.id) || !status || ['idle', 'loading'].includes(status.state)) {
      return false
    }
    return status.state !== 'error' || retriesAlone(status)
  }

  async function checkLink(machineId) {
    try {
      await api.machineCheck(machineId)
    } catch (error) {
      console.error(error)
    }
  }

  async function lookAgain(machineId) {
    delete retries[machineId]
    if (state.status[machineId].state === 'error') {
      restartGrace(machineId)
    } else {
      await checkLink(machineId)
    }
    if (state.machines.some((machine) => machine.id === machineId)) {
      await refreshSessions(machineId)
    }
  }

  function resumed() {
    state.resumes += 1
    transcripts.purge()
    return Promise.all(state.machines.filter(looksAgainAt).map((machine) => lookAgain(machine.id)))
  }

  async function resolveKey({ choice, path, filePassphrase }) {
    if (choice === IMPORT_KEY) {
      return api.keyAdd({ path, filePassphrase })
    }
    if (choice === PASSWORD) {
      return { name: '', publicKey: '', installCommand: '' }
    }
    if (!choice) {
      return { name: '', publicKey: state.key.publicKey || '', installCommand: state.key.installCommand || '' }
    }
    const found = (await api.keyList()).find((key) => key.name === choice)
    if (!found) {
      throw { code: 'key_unknown' }
    }
    return found
  }

  function previewKey(selection) {
    return selection.choice === IMPORT_KEY ? api.keyPreview(selection) : resolveKey(selection)
  }

  async function releaseKey(name) {
    try {
      await api.keyRelease(name)
    } catch (error) {
      console.error(error)
    }
  }

  async function addMachineWithKey(form, hostKey, selection) {
    const signIn = signInOf(selection)
    const { name } = await resolveKey(selection)
    try {
      return await addMachine({ ...form, ...signIn, key: name }, hostKey)
    } catch (error) {
      if (name) {
        await releaseKey(name)
      }
      throw error
    }
  }

  function forgetListingOf(machineId) {
    delete state.sessions[machineId]
    delete stamps[machineId]
    forgetHiddenOf(machineId)
    settlePeeked(machineId)
  }

  async function adoptSavedMove(machine) {
    let saved
    try {
      saved = (await api.machinesList()).find((item) => item.id === machine.id)
    } catch (error) {
      console.error(error)
      return
    }
    if (!saved || (saved.host === machine.host && saved.port === machine.port && saved.user === machine.user)) {
      return
    }
    replaceMachine(saved)
    forgetListingOf(machine.id)
    await reconnect(machine.id)
  }

  async function updateMachine(machine, form, hostKey, selection) {
    const signIn = signInOf(selection)
    const { name } = await resolveKey(selection)
    const moved = form.host !== machine.host || form.port !== machine.port
    let updated
    try {
      updated = await api.machineUpdate(machine.id, { ...form, ...signIn, key: name, hostKey: moved ? hostKey : null })
    } catch (error) {
      if (name && name !== machine.key) {
        await releaseKey(name)
      }
      await adoptSavedMove(machine)
      throw error
    }
    replaceMachine(updated)
    forgetInstallError(machine.id)
    if (moved || form.user !== machine.user) {
      forgetListingOf(machine.id)
    }
    if (!moved && hostKey && hostKey !== machine.hostKey) {
      replaceMachine(await api.machineTrustHostKey(machine.id, hostKey))
    }
    await reconnect(machine.id)
    return updated
  }

  async function lacksEngine(test) {
    try {
      await api.machineTest(test)
      return false
    } catch (error) {
      if (normalizeError(error).code !== 'engine_required') {
        throw error
      }
      return true
    }
  }

  async function saveMachine({ machine, form, hostKey, selection, cancelled = () => false, withEngine = false }) {
    const { host, port, user } = form
    const signIn = signInOf(selection)
    const stored = machine && signIn.signIn === 'password' ? { machineId: machine.id } : {}
    const test = { host, port, user, hostKey: hostKey || machine.hostKey, ...keySource(selection), ...signIn, ...stored }
    let needsEngine = false
    if (machine || withEngine) {
      needsEngine = await lacksEngine(test)
    } else {
      await api.machineTest(test)
    }
    if (cancelled()) {
      return null
    }
    const saved = await (machine ? updateMachine(machine, form, hostKey, selection) : addMachineWithKey(form, hostKey, selection))
    if (needsEngine && withEngine) {
      await installEngine(saved.id)
    }
    return saved
  }

  async function installEngineOnce(machineId) {
    state.engine[machineId] = { installing: true, error: null }
    try {
      await api.engineInstall(machineId)
    } catch (error) {
      console.error(error)
      state.engine[machineId] = { installing: false, error: normalizeError(error) }
      return
    }
    await refreshSessions(machineId)
    delete state.engine[machineId]
  }

  function listHooks(machineId) {
    return api.hooksList(machineId)
  }

  function setHook(machineId, agent, installed) {
    return api.hookSet(machineId, agent, installed)
  }

  async function updateEngineForHooks(machineId) {
    updatingForHooks.add(machineId)
    try {
      await api.engineUpdate(machineId)
    } finally {
      updatingForHooks.delete(machineId)
    }
    await refreshSessions(machineId)
    return api.hooksList(machineId)
  }

  function installEngine(machineId) {
    installing[machineId] ||= installEngineOnce(machineId).finally(() => {
      delete installing[machineId]
    })
    return installing[machineId]
  }

  async function announcesWindows(host, port) {
    try {
      return (await api.machineProbe(host, port)).windows
    } catch (error) {
      console.error(error)
      return null
    }
  }

  async function renameMachine(machineId, label) {
    arrangement += 1
    replaceMachine(await api.machineRename(machineId, label))
  }

  async function orderMachines(ids) {
    const previous = state.machines.map((machine) => machine.id)
    state.machines = inOrder(state.machines, ids, 'id')
    arrangement += 1
    try {
      state.machines = await api.machinesOrder(ids)
    } catch (error) {
      state.machines = inOrder(state.machines, previous, 'id')
      throw error
    }
  }

  async function orderSessions(machineId, names) {
    const previous = (state.sessions[machineId] || []).map((session) => session.name)
    pendingOrder[machineId] = names
    state.sessions[machineId] = placed(machineId, state.sessions[machineId] || [])
    try {
      await inTurn(machineId, () => api.sessionsOrder(machineId, names))
    } catch (error) {
      if (pendingOrder[machineId] === names) {
        delete pendingOrder[machineId]
        state.sessions[machineId] = inOrder(state.sessions[machineId] || [], previous, 'name')
      }
      throw error
    }
    await refreshSessions(machineId)
    if (pendingOrder[machineId] === names) {
      delete pendingOrder[machineId]
    }
  }

  async function orderTabs(machineId, session, names) {
    const key = selectionKey(machineId, session)
    const listed = (state.sessions[machineId] || []).find((item) => item.name === session)
    const previous = (listed?.tabs || []).map((tab) => tab.tmuxName)
    pendingTabs[key] = names
    state.sessions[machineId] = placed(machineId, state.sessions[machineId] || [])
    try {
      await inTurn(machineId, () => api.tabsOrder(machineId, session, names))
    } catch (error) {
      if (pendingTabs[key] === names) {
        pendingTabs[key] = previous
        state.sessions[machineId] = placed(machineId, state.sessions[machineId] || [])
        delete pendingTabs[key]
      }
      throw error
    }
    await refreshSessions(machineId)
    if (pendingTabs[key] === names) {
      delete pendingTabs[key]
    }
  }

  async function renameSession(machineId, session, text) {
    let name
    renaming = true
    try {
      name = await api.sessionRename(machineId, session, text)
    } finally {
      renaming = false
    }
    const listed = (state.sessions[machineId] || []).find((item) => item.name === session)
    if (listed) {
      listed.label = text
    }
    if (name !== session) {
      followRename(machineId, session, name, listed)
    }
    await refreshSessions(machineId)
  }

  function followRename(machineId, session, name, listed) {
    renameSeen(machineId, session, name)
    renameHidden(machineId, session, name)
    renameStamps(machineId, session, name)
    renameReporting(machineId, session, name)
    const previousKey = selectionKey(machineId, session)
    const activeTab = state.activeTab[previousKey]
    if (activeTab) {
      state.activeTab[selectionKey(machineId, name)] = activeTab.replace(`drv_${session}_`, `drv_${name}_`)
      delete state.activeTab[previousKey]
    }
    if (listed) {
      listed.name = name
      listed.tabs = listed.tabs.map((tab) => ({ ...tab, tmuxName: tab.tmuxName.replace(`drv_${session}_`, `drv_${name}_`) }))
    }
    if (state.selection?.machineId === machineId && state.selection.session === session) {
      state.selection = { machineId, session: name }
    }
  }

  async function deleteSession(machineId, session) {
    const tabs = (state.sessions[machineId] || []).find((item) => item.name === session)?.tabs || []
    try {
      await api.sessionDelete(machineId, session)
    } catch (error) {
      if (normalizeError(error).code === 'engine_list_unsaved') {
        forgetSession(machineId, session, tabs)
      }
      await refreshSessions(machineId)
      throw error
    }
    forgetSession(machineId, session, tabs)
    await refreshSessions(machineId)
  }

  function forgetSession(machineId, session, tabs) {
    forgetHiddenHere(machineId, session)
    dropNotices(machineId, session)
    tabs.forEach((tab) => keepDraft(draftId(machineId, tab.tmuxName), ''))
    state.sessions[machineId] = (state.sessions[machineId] || []).filter((item) => item.name !== session)
    settlePeeked(machineId)
    delete state.activeTab[selectionKey(machineId, session)]
    if (state.selection?.machineId === machineId && state.selection.session === session) {
      state.selection = null
    }
  }

  function select(machineId, session) {
    state.selection = { machineId, session }
    dropNotices(machineId, session)
    reconcileSelection()
  }

  function selectTab(machineId, session, tmuxName) {
    state.activeTab[selectionKey(machineId, session)] = tmuxName
  }

  async function addSession(machineId) {
    const created = await api.sessionCreate(machineId, DEFAULT_COLS, DEFAULT_ROWS)
    forgetHiddenHere(machineId, created.name)
    await refreshSessions(machineId)
    select(machineId, created.name)
    selectTab(machineId, created.name, created.tabs[0].tmuxName)
    return created
  }

  async function addTab(machineId, session, kind) {
    const fromTab = state.activeTab[selectionKey(machineId, session)]
    const tab = await api.tabCreate(machineId, session, kind, fromTab, DEFAULT_COLS, DEFAULT_ROWS)
    await refreshSessions(machineId)
    select(machineId, session)
    selectTab(machineId, session, tab.tmuxName)
    return tab
  }

  async function renameTab(machineId, tmuxName, title) {
    try {
      await api.tabRename(machineId, tmuxName, title)
      const tab = (state.sessions[machineId] || []).flatMap((session) => session.tabs).find((item) => item.tmuxName === tmuxName)
      if (tab) {
        tab.title = title
      }
    } finally {
      await refreshSessions(machineId)
    }
  }

  async function killTab(machineId, tmuxName) {
    try {
      await api.tabKill(machineId, tmuxName)
    } finally {
      await refreshSessions(machineId)
    }
  }

  function pollOnce() {
    const now = clock()
    return Promise.all(state.machines.filter((machine) => isDue(machine.id, now)).map((machine) => refreshSessions(machine.id)))
  }

  return {
    start,
    hasNoMachine,
    skipKey,
    refreshKey,
    createKey,
    unlockKey,
    importKey,
    dismissKeyRefusal,
    listKeyCandidates: () => api.keyCandidates(),
    listKeys: () => api.keyList(),
    pickKey: () => api.keyPick(),
    dropPickedKey: () => api.keyPickDrop(),
    resolveKey,
    previewKey,
    releaseKey,
    addMachineWithKey,
    saveMachine,
    installEngine,
    listHooks,
    setHook,
    updateEngineForHooks,
    announcesWindows,
    reconnect,
    addMachine,
    addLocalMachine,
    localAvailable,
    removeMachine,
    renameMachine,
    renameSession,
    deleteSession,
    orderMachines,
    holdMachines,
    orderSessions,
    orderTabs,
    trustHostKey,
    refreshSessions,
    stateReported,
    reportsStates,
    linkLost,
    select,
    selectTab,
    markSeen,
    setLanguage,
    readAppearance,
    chooseTheme,
    customizeTheme,
    fold,
    hide,
    unhide,
    peek,
    openNotice,
    closeNotice,
    setNotices,
    setSounds,
    setDictationLanguage,
    setDictationLimits,
    setInterrupting,
    keepCheck,
    noteReading,
    noteTimes,
    readOutput,
    setShortcut,
    readVoice,
    chooseTranscriber,
    setVoiceAddress,
    setVoiceKey,
    testVoice,
    readSpeech,
    readSpeechDevice,
    chooseSpeech,
    setSpeechAddress,
    setSpeechKey,
    testSpeech,
    setQuiet,
    addSession,
    addTab,
    renameTab,
    killTab,
    pollOnce,
    resumed,
    probeMachine: (host, port) => api.machineProbe(host, port)
  }
}

export const actions = createFleetActions()

function windowHidden() {
  return globalThis.document?.visibilityState === 'hidden'
}

function watchReturns(back) {
  function onVisibility() {
    if (windowHidden()) {
      fleet.leftAt = Date.now()
    } else {
      back()
    }
  }
  function onOnline() {
    if (!windowHidden()) {
      back()
    }
  }
  globalThis.document?.addEventListener('visibilitychange', onVisibility)
  globalThis.window?.addEventListener('online', onOnline)
  return () => {
    globalThis.document?.removeEventListener('visibilitychange', onVisibility)
    globalThis.window?.removeEventListener('online', onOnline)
  }
}

export function startPolling() {
  stopPolling()
  let lastTick = Date.now()
  pollTimer = setInterval(() => {
    const slept = Date.now() - lastTick > AWAY_GAP_MS
    lastTick = Date.now()
    if (windowHidden()) {
      return
    }
    if (slept) {
      actions.resumed()
    } else {
      actions.pollOnce()
    }
  }, POLL_INTERVAL_MS)
  stopWatchingReturns = watchReturns(() => {
    lastTick = Date.now()
    actions.resumed()
  })
}

export function stopPolling() {
  if (pollTimer) {
    clearInterval(pollTimer)
    pollTimer = null
  }
  stopWatchingReturns?.()
  stopWatchingReturns = null
}

export function findSession(machineId, session) {
  const machine = fleet.machines.find((item) => item.id === machineId)
  const found = (fleet.sessions[machineId] || []).find((item) => item.name === session)
  if (!machine || !found) {
    return null
  }
  return { machine, session: found, activeTab: fleet.activeTab[selectionKey(machineId, session)] }
}
