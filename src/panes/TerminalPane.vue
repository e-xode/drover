<script setup>
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { FitAddon } from '@xterm/addon-fit'
import { Terminal } from '@xterm/xterm'
import { backend } from '../backend'
import { clipboardRequestHandler, clipboardWriteAllowed, isPasteShortcut, pastedImage, selectionCopier, writeClipboard } from '../shared/clipboard'
import { columnDragging } from '../shared/columnWidth'
import { usePulseWhile } from '../shared/usePulse'
import { demo } from '../shared/demo'
import { errorKey, stopsRetrying, stopsTab } from '../shared/errors'
import { focusTerminal, leaveTextField, muteKeyboard, unmuteKeyboard, whenKeyboardHides } from '../shared/focus'
import { afterAsked, afterExit, afterReturn, afterStall, attemptsAfter, boundWait, exitCause, isTyped, mayBeUnsent, mayPass, openingState, reattachPlan, reattaches, stillAttached, veilOf, within } from '../shared/link'
import { isCopyShortcut, wordEditSequence } from '../shared/keyboard'
import { controlByte, isOneCharacter, textToBytes } from '../shared/bytes'
import { reportsDone, statusReportHandler } from '../shared/statusReport'
import { spaced } from '../shared/prompt'
import { createWriteQueue } from '../shared/writeQueue'
import { linkTo } from '../shared/webAddress'
import { createSendControl } from '../shared/sendControl'
import { useBackLayer } from '../shared/useBackLayer'
import { dictatesWith } from '../shared/voice'
import AppIcon from '../components/AppIcon.vue'
import LinkDialog from '../components/LinkDialog.vue'
import { actions, fleet } from '../stores/fleet'
import { createComposition } from './composition'
import { createDictationPreview } from './dictationPreview'
import { frameSize, rememberFrameSize } from './frameSize'
import { createGpuRenderer } from './gpuRenderer'
import { createHeldOutput } from './heldOutput'
import { createLinks } from './links'
import { createPaneGrid } from './paneGrid'
import { clipboardText, pasteInto } from './pasting'
import { createPasteGate, createPromptWatcher, inputState, onAnswerRow } from './promptWatcher'
import { useSelectionClosing } from './selectionClosing'
import SelectionTools from './SelectionTools.vue'
import { terminalOptions, themeOptions } from './terminalOptions'
import { createTouchScroll, rowsPerReport } from './touchScroll'
import { createTouchSelection } from './touchSelection'

const RESIZE_PAUSE_MS = 100
const CLOSE_STALL_MS = 2000
const RETRY_SHOWN_MS = 800
const CLIPBOARD_REQUEST = 52
const STATUS_REPORT = 7501

const props = defineProps({
  machineId: { type: String, required: true },
  tab: { type: Object, required: true },
  active: { type: Boolean, default: false }
})
const emit = defineEmits(['settled', 'type-password'])
const { t } = useI18n()
const coarse = window.matchMedia('(pointer: coarse)').matches
const dictates = computed(() => dictatesWith(fleet.voice))
const root = ref(null)
const host = ref(null)
const veilBox = ref(null)
const state = ref('connecting')
const cause = ref('')
const asked = ref(false)
const redrawing = ref(false)
const veil = computed(() => {
  if (redrawing.value) {
    return { calm: true, immediate: asked.value }
  }
  return veilOf(state.value, cause.value, fleet.status[props.machineId], asked.value)
})
const unanswered = ref(false)
const stillUnanswered = computed(() => unanswered.value && mayPass(cause.value) && fleet.status[props.machineId]?.state !== 'ok')
const ctrlArmed = ref(false)
const sendingImage = ref(false)
const statusError = ref('')
const offered = ref(null)
const received = ref(false)
const prompted = ref(false)
const answerRow = ref(false)
const pasteBlocked = ref('')
const selected = shallowRef(null)
const sendControl = createSendControl({
  kind: () => props.tab.kind,
  attached: () => state.value === 'attached',
  veiled: () => Boolean(veil.value),
  connected: isAttached,
  placed: () => prompted.value,
  write: send,
  disarm: () => (ctrlArmed.value = false)
})
usePulseWhile('loading', () => props.active && (veil.value ? veil.value.calm : !received.value))

let terminal = null
let fit = null
let connection = null
let observer = null
let retryTimer = null
let attempts = 0
let attachedAt = null
let disposed = false
let opening = false
let started = false
let outgoing = null
let grid = null
let resizeTimer = null
let gpu = null
let composition = null
let preview = null
let selection = null
let touchScroll = null
let touchSelection = null
let output = null
let promptWatcher = null
let pasteGate = null
let links = null
let wroteAt = 0
let heardAt = 0
let droppedAt = 0
let cut = {}
let relisting = false
let redrawn = null
let resumesAtAsk = 0
let unlisten = null
let unwatchKeyboard = null
let doneAt = null
const boundAsked = boundWait(askedTooLong)

useBackLayer(() => Boolean(selected.value), endSelection)
const closing = useSelectionClosing({
  shown: () => props.active,
  veiled: () => Boolean(veil.value),
  behind: () => Boolean(output?.behind()),
  end: endSelection
})

function endSelection() {
  touchSelection?.end()
}

function shown() {
  return received.value && !output?.behind()
}

function send(text) {
  if (connection) {
    outgoing.push(textToBytes(text))
    if (isTyped(text)) {
      wroteAt = Date.now()
    }
  } else if (veil.value && isTyped(text)) {
    droppedAt = Date.now()
  }
}

function takeControl(text) {
  if (!ctrlArmed.value || text.startsWith('\x1b')) {
    return false
  }
  ctrlArmed.value = false
  const control = controlByte(text)
  if (control) {
    send(control)
    return true
  }
  return isOneCharacter(text)
}

function onInput(text) {
  if (closing.typed(text) && !takeControl(text)) {
    send(text)
  }
}

function onStatusReport(data) {
  if (reportsDone(data)) {
    doneAt = performance.now()
  }
  actions.stateReported(props.machineId)
}

function showContent() {
  received.value = true
  emit('settled')
}

function endRedraw() {
  redrawing.value = false
  asked.value = false
  redrawn?.()
  redrawn = null
}

function noteCut() {
  cut = { wroteAt, heardAt, leftAt: fleet.leftAt, now: Date.now() }
}

function giveUp(resumesBefore) {
  const next = afterStall(fleet.resumes !== resumesBefore)
  clearTimeout(retryTimer)
  asked.value = false
  cause.value = next.cause
  state.value = next.state
  emit('settled')
  if (next.attach) {
    connect()
  }
}

function dropSilent() {
  const silent = connection
  noteCut()
  connection = null
  attachedAt = null
  ctrlArmed.value = false
  grid.detached()
  endRedraw()
  silent.close().catch((err) => console.error(err))
}

function boundRedraw(opened) {
  const resumesBefore = fleet.resumes
  within(new Promise((resolve) => (redrawn = resolve))).catch((err) => {
    console.error(err)
    if (!disposed && connection === opened) {
      dropSilent()
      giveUp(resumesBefore)
    }
  })
}

function askedTooLong() {
  unanswered.value = true
  if (redrawing.value) {
    dropSilent()
  }
  giveUp(resumesAtAsk)
}

function tellWhatMayBeUnsent() {
  if (mayBeUnsent({ ...cut, droppedAt })) {
    statusError.value = 'terminal.unsent'
  }
  cut = {}
  wroteAt = 0
  droppedAt = 0
}

function copyWhenShown(text) {
  if (props.active) {
    writeClipboard(text)
  }
}

function isAttached() {
  return Boolean(connection)
}

async function sendImage(file) {
  sendingImage.value = true
  statusError.value = ''
  const through = connection
  try {
    const bytes = new Uint8Array(await file.arrayBuffer())
    const path = await backend.imageUpload(props.machineId, bytes)
    if (!disposed && stillAttached(through, connection)) {
      sendControl.edited()
      terminal.paste(`${path} `)
      focus()
    }
  } catch (err) {
    console.error(err)
    statusError.value = errorKey(err)
  }
  sendingImage.value = false
}

async function launch(address) {
  offered.value = null
  statusError.value = ''
  try {
    await backend.openLink(address)
  } catch (err) {
    console.error(err)
    statusError.value = demo ? 'demo.noLink' : 'about.openFailed'
  }
}

function openAddress(uri, shown, alone) {
  const link = linkTo(uri, shown, alone)
  if (link?.direct) {
    launch(link.address)
  } else if (link) {
    offered.value = link
  }
}

async function dismissLink() {
  offered.value = null
  if (!coarse) {
    await nextTick()
    focus()
  }
}

function onPaste(event) {
  const file = pastedImage(event.clipboardData)
  if (file) {
    event.preventDefault()
    event.stopPropagation()
    if (props.active && isAttached()) {
      sendImage(file)
    }
  }
}

function onSelectionChange() {
  if (!touchSelection?.isOpen()) {
    selection.changed()
  }
}

function onPointerReleased() {
  if (props.active && !touchSelection?.isOpen()) {
    selection.released()
  }
}

function copySelected() {
  const text = touchSelection.text()
  output.mute()
  endSelection()
  if (text) {
    writeClipboard(text)
  }
}

async function pasteClipboard() {
  output.mute()
  endSelection()
  statusError.value = ''
  if (!isAttached()) {
    return
  }
  const through = connection
  const text = await clipboardText(backend.clipboardRead)
  await new Promise((resolve) => terminal.write('', resolve))
  if (disposed || !stillAttached(through, connection)) {
    return
  }
  if (!text) {
    statusError.value = 'terminal.nothingToPaste'
    return
  }
  settleInput()
  sendControl.edited()
  paste(text)
}

function mayWriteClipboard() {
  return clipboardWriteAllowed(props.active, host.value)
}

function onKey(event) {
  if (isCopyShortcut(event)) {
    event.preventDefault()
    if (event.type === 'keydown') {
      selection.copy()
    }
    return false
  }
  const sequence = wordEditSequence(event)
  if (sequence) {
    event.preventDefault()
    if (event.type === 'keydown') {
      send(sequence)
    }
    return false
  }
  return !isPasteShortcut(event)
}

function canFit() {
  return props.active && host.value && host.value.clientWidth !== 0 && !gpu.isPending()
}

function resize() {
  if (canFit()) {
    grid.fitVisible()
    promptWatcher?.refresh()
  }
}

function resizeShown() {
  if (canFit()) {
    grid.fitShown()
  }
}

function followFrame() {
  return !props.active && grid.followFrame()
}

function watchPrompt() {
  return createPromptWatcher(terminal, {
    kind: () => props.tab.kind,
    engine: () => props.tab.engine,
    active: () => props.active,
    wanted: () => sendControl.pending.value,
    found: (value) => (prompted.value = value),
    filled: sendControl.filled,
    waits: () => !coarse && props.tab.state?.name === 'waiting',
    answered: (value) => (answerRow.value = value)
  })
}

async function show() {
  await gpu.attach()
  if (disposed || !props.active) {
    return
  }
  resizeShown()
  muteKeyboard(terminal.textarea)
  focus()
  start()
  promptWatcher?.refresh()
}

function resizeAfterPause() {
  clearTimeout(resizeTimer)
  resizeTimer = setTimeout(resize, RESIZE_PAUSE_MS)
}

function start() {
  if (!started) {
    started = true
    connect()
  }
}

function follow(next) {
  state.value = next.state
  if (next.retryIn !== null) {
    clearTimeout(retryTimer)
    retryTimer = setTimeout(connect, next.retryIn)
    attempts += 1
  }
}

async function onExit({ failure = null, lost = false } = {}) {
  endSelection()
  connection = null
  ctrlArmed.value = false
  endRedraw()
  grid.detached()
  if (disposed) {
    return
  }
  emit('settled')
  if (lost && attachedAt !== null) {
    noteCut()
  }
  attempts = attemptsAfter(attempts, attachedAt === null ? 0 : Date.now() - attachedAt)
  attachedAt = null
  cause.value = exitCause({ lost, failure })
  state.value = afterExit({ lost, failure, stopped: false, attempts: 0 }).state
  if (document.visibilityState === 'hidden' && state.value === 'lost' && !stopsRetrying(failure)) {
    return
  }
  if (lost) {
    actions.linkLost(props.machineId)
  }
  relisting = true
  await actions.refreshSessions(props.machineId)
  relisting = false
  if (disposed || connection || opening || state.value === 'reconnecting') {
    return
  }
  const status = fleet.status[props.machineId]
  const stopped = stopsRetrying(failure) || stopsTab(status?.error || status?.needs, props.tab)
  follow(afterExit({ lost, failure, stopped, attempts, reachable: status?.state === 'ok' }))
}

async function connect() {
  clearTimeout(retryTimer)
  if (disposed || connection || opening) {
    return
  }
  opening = true
  state.value = openingState(state.value)
  let ended = false
  let opened = null
  let failure = null
  let lost = false
  let drawn = false
  let abandoned = false
  const size = grid.current()
  const resumesBefore = fleet.resumes
  try {
    const attempt = backend.terminalOpen(props.machineId, props.tab.tmuxName, size.cols, size.rows, {
      onData(bytes) {
        if (abandoned) {
          return
        }
        output.write(bytes)
        drawn = true
        heardAt = Date.now()
        if (redrawing.value) {
          endRedraw()
        }
        if (!received.value) {
          showContent()
        }
      },
      onExit(exit) {
        ended = true
        lost = Boolean(exit?.lost)
        if (connection === opened && opened) {
          onExit({ lost })
        }
      }
    })
    opened = await within(attempt, (late) => late.close())
  } catch (err) {
    console.error(err)
    ended = true
    failure = err
  }
  opening = false
  if (failure?.stalled) {
    abandoned = true
    if (!disposed) {
      giveUp(resumesBefore)
    }
    return
  }
  if (disposed || ended) {
    if (opened) {
      opened.close().catch((err) => console.error(err))
    }
    if (!disposed) {
      onExit({ failure, lost })
    }
    return
  }
  connection = opened
  outgoing = createWriteQueue((bytes) => opened.write(bytes))
  grid.attached(size, (cols, rows) => opened.resize(cols, rows))
  const held = Boolean(veilBox.value?.contains(document.activeElement))
  redrawing.value = openingState(state.value) === 'reconnecting' && !drawn
  if (redrawing.value) {
    boundRedraw(opened)
  } else {
    asked.value = false
  }
  state.value = 'attached'
  unanswered.value = false
  tellWhatMayBeUnsent()
  attachedAt = Date.now()
  resize()
  followFrame()
  if (held) {
    await nextTick()
    focus()
  }
}

function pause(duration) {
  return new Promise((resolve) => setTimeout(resolve, duration))
}

async function reconnectNow() {
  attempts = 0
  clearTimeout(retryTimer)
  resumesAtAsk = fleet.resumes
  asked.value = true
  state.value = 'reconnecting'
  veilBox.value?.focus()
  await Promise.all([actions.reconnect(props.machineId), pause(RETRY_SHOWN_MS)])
  const taken = disposed || Boolean(connection) || opening
  const next = afterAsked({ taken, status: fleet.status[props.machineId], tab: props.tab })
  if (!next) {
    return
  }
  if (next.attach) {
    connect()
    return
  }
  asked.value = false
  cause.value = next.cause
  unanswered.value = true
  follow(next)
}

function coversTheTerminal() {
  return Boolean(veil.value && !veil.value.calm)
}

function focus() {
  focusTerminal(coversTheTerminal() ? veilBox.value : terminal)
}

function type() {
  const scrolled = touchScroll?.consumeDrag()
  if (touchSelection?.dismiss() || links?.consume() || scrolled || !sendControl.acceptsTap()) {
    return
  }
  unmuteKeyboard(terminal?.textarea)
  focus()
}

function textBeforeCursor() {
  const buffer = terminal.buffer.active
  return buffer.getLine(buffer.baseY + buffer.cursorY)?.getCell(buffer.cursorX - 1)?.getChars() || ''
}

function input() {
  if (disposed || !isAttached()) {
    return 'hidden'
  }
  return inputState(terminal, { kind: props.tab.kind, engine: props.tab.engine, drawn: shown() })
}

function insert(text, { answer = false } = {}) {
  if (disposed || !isAttached() || !pasteGate.lets(answer)) {
    return false
  }
  settleInput()
  sendControl.dictated()
  paste(spaced(text, textBeforeCursor()))
  return true
}

function holdsAnswerRow() {
  return !coarse && !disposed && isAttached() && shown() && onAnswerRow(terminal, { kind: props.tab.kind, engine: props.tab.engine })
}

function settleInput() {
  preview?.show('')
  composition?.finish()
  ctrlArmed.value = false
}

function paste(text) {
  const answering = holdsAnswerRow()
  pasteInto(terminal, text)
  if (!answering) {
    sendControl.inserted()
  }
  promptWatcher?.refresh()
}

function followVoice(on) {
  if (on && !promptWatcher) {
    promptWatcher = watchPrompt()
    promptWatcher.refresh()
  } else if (!on && promptWatcher) {
    promptWatcher.dispose()
    promptWatcher = null
    prompted.value = false
    answerRow.value = false
  }
}

function hush() {
  composition?.finish()
  ctrlArmed.value = false
  leaveTextField()
  if (coarse) {
    muteKeyboard(terminal.textarea)
    terminal.blur()
  } else {
    focus()
  }
}

async function holdFocus() {
  await nextTick()
  if (props.active && host.value?.contains(document.activeElement)) {
    veilBox.value?.focus()
  }
}

onMounted(() => {
  terminal = new Terminal(terminalOptions(fleet.settings.terminal, fleet.appearance))
  fit = new FitAddon()
  terminal.loadAddon(fit)
  terminal.open(host.value)
  touchScroll = createTouchScroll(terminal, { rowsForReport: () => rowsPerReport(props.tab) })
  output = createHeldOutput(terminal, { overflowed: endSelection, caughtUp: () => pasteGate?.look() })
  if (coarse) {
    touchSelection = createTouchSelection(terminal, {
      surface: host.value,
      frame: root.value,
      output,
      changed: (view) => (selected.value = view),
      pressed: () => touchScroll.stop()
    })
  }
  links = createLinks(terminal, { open: openAddress, dragged: () => touchScroll.isDrag() })
  composition = createComposition(terminal, { coarse, intercept: takeControl })
  preview = createDictationPreview(terminal, {
    screen: () => (state.value === 'attached' && received.value && !veil.value ? { kind: props.tab.kind, engine: props.tab.engine, answer: !coarse } : null)
  })
  pasteGate = createPasteGate(terminal, {
    screen: () => ({ kind: props.tab.kind, engine: props.tab.engine, drawn: shown() }),
    blocked: (reason) => (pasteBlocked.value = reason)
  })
  followVoice(dictates.value)
  terminal.onData(onInput)
  terminal.attachCustomKeyEventHandler(onKey)
  selection = selectionCopier(terminal, copyWhenShown)
  terminal.onSelectionChange(onSelectionChange)
  window.addEventListener('mouseup', onPointerReleased)
  terminal.parser.registerOscHandler(STATUS_REPORT, statusReportHandler(onStatusReport))
  terminal.parser.registerOscHandler(CLIPBOARD_REQUEST, clipboardRequestHandler(() => !output.muted() && mayWriteClipboard(), writeClipboard))
  host.value.addEventListener('paste', onPaste, true)
  unlisten = sendControl.listen(host.value)
  grid = createPaneGrid({ terminal, fit, frame: frameSize, remember: rememberFrameSize, held: () => columnDragging.value })
  gpu = createGpuRenderer(terminal, fleet.settings.terminal.renderer, { onLost: resize })
  observer = new ResizeObserver(resizeAfterPause)
  observer.observe(host.value)
  if (coarse) {
    unwatchKeyboard = whenKeyboardHides(() => muteKeyboard(terminal.textarea))
  }
  if (props.active) {
    show()
  } else if (followFrame()) {
    start()
  }
})

watch(
  () => fleet.appearance,
  (appearance) => {
    if (terminal) {
      Object.assign(terminal.options, themeOptions(appearance))
    }
  }
)

watch(
  () => props.active,
  async (active) => {
    if (!active) {
      ctrlArmed.value = false
      offered.value = null
      preview.show('')
      touchScroll.stop()
      terminal.blur()
      gpu.release()
      promptWatcher?.refresh()
      return
    }
    await nextTick()
    if (!disposed) {
      show()
    }
  }
)

watch(dictates, (on) => {
  if (terminal) {
    followVoice(on)
  }
})

watch(columnDragging, (dragging) => {
  if (!dragging) {
    resize()
  }
})

watch([() => props.tab.kind, () => props.tab.engine, () => props.tab.state?.name], () => {
  promptWatcher?.refresh()
  pasteGate?.look()
  preview?.refresh()
})

watch(
  () => Boolean(veil.value),
  () => preview?.refresh()
)

watch(asked, boundAsked)

watch(coversTheTerminal, (covers) => {
  if (covers) {
    holdFocus()
  }
})

watch(
  () => fleet.resumes,
  () => {
    const taken = Boolean(connection) || opening
    const next = afterReturn({ veiled: Boolean(veil.value), taken, status: fleet.status[props.machineId], tab: props.tab })
    if (!next) {
      return
    }
    clearTimeout(retryTimer)
    unanswered.value = false
    if (next.attach) {
      attempts = 0
      connect()
      return
    }
    asked.value = false
    cause.value = next.cause
    state.value = next.state
  }
)

watch(
  () => fleet.status[props.machineId]?.state,
  (now, before) => {
    if (!relisting && reattaches(state.value, before, now)) {
      const plan = reattachPlan()
      clearTimeout(retryTimer)
      attempts = plan.attempts
      retryTimer = setTimeout(connect, plan.retryIn)
    }
  }
)

watch(
  () => [frameSize.cols, frameSize.rows],
  () => {
    if (terminal && followFrame()) {
      start()
    }
  }
)

onBeforeUnmount(() => {
  disposed = true
  redrawn?.()
  boundAsked(false)
  clearTimeout(retryTimer)
  clearTimeout(resizeTimer)
  observer?.disconnect()
  host.value?.removeEventListener('paste', onPaste, true)
  unlisten?.()
  unwatchKeyboard?.()
  window.removeEventListener('mouseup', onPointerReleased)
  if (connection) {
    const closing = connection
    outgoing
      .whenEmpty(CLOSE_STALL_MS)
      .then(() => closing.close())
      .catch((err) => console.error(err))
  }
  output?.drop()
  touchSelection?.dispose()
  gpu?.release()
  composition?.dispose()
  preview?.dispose()
  promptWatcher?.dispose()
  pasteGate?.release()
  links?.dispose()
  touchScroll?.dispose()
  terminal?.dispose()
})

defineExpose({
  sendKey(sequence) {
    if (!closing.key(sequence)) {
      return false
    }
    composition?.finish()
    ctrlArmed.value = false
    sendControl.pressed(sequence)
  },
  armCtrl() {
    ctrlArmed.value = isAttached() && !ctrlArmed.value
    if (ctrlArmed.value) {
      leaveTextField()
    }
  },
  openKeyboard() {
    unmuteKeyboard(terminal.textarea)
    terminal.blur()
    terminal.focus()
  },
  disarmCtrl() {
    ctrlArmed.value = false
  },
  doneAt: () => doneAt,
  input,
  insert,
  pasteBlocked,
  releasePaste: () => pasteGate?.release(),
  answerRow,
  holdsAnswerRow,
  preview: (text) => preview?.show(text),
  submit() {
    return closing.enter() && sendControl.submit()
  },
  sendable: computed(() => sendControl.sendable.value && prompted.value),
  unplaced: computed(() => sendControl.sendable.value && !prompted.value),
  offering: sendControl.pending,
  noticed: computed(() => statusError.value !== '' || Boolean(selected.value)),
  edits: sendControl.edits,
  settle() {
    if (shown() && sendControl.sendable.value && prompted.value) {
      settleInput()
    }
  },
  hush,
  ready: computed(() => state.value === 'attached' && received.value && !veil.value),
  attached: computed(() => state.value === 'attached'),
  ctrlArmed,
  focus
})
</script>

<template>
  <div ref="root" class="terminal-pane">
    <div ref="host" class="terminal-pane__screen" @click="type"></div>
    <SelectionTools
      v-if="selected"
      :view="selected"
      @copy="copySelected"
      @paste="pasteClipboard"
      @grab="touchSelection.grab"
      @drag="touchSelection.drag"
      @drop="touchSelection.drop"
    />
    <div v-if="state === 'attached' && (sendingImage || statusError)" class="terminal-pane__status" role="status">
      <span v-if="sendingImage">{{ t('terminal.sendingImage') }}</span>
      <template v-else>
        <span class="error-text">{{ t(statusError) }}</span>
        <button class="button" type="button" @click="statusError = ''">{{ t('common.close') }}</button>
      </template>
    </div>
    <div v-if="!received && !veil" class="terminal-pane__waiting" role="status" :aria-label="t('terminal.connecting')">
      <AppIcon name="loading" large />
    </div>
    <div v-else-if="state === 'connecting' || state === 'ended'" class="terminal-pane__status" role="status">
      <span>{{ t('terminal.connecting') }}</span>
    </div>
    <div
      v-if="veil"
      ref="veilBox"
      class="terminal-pane__veil"
      :class="{ 'terminal-pane__veil--calm': veil.calm, 'terminal-pane__veil--immediate': veil.immediate }"
      tabindex="-1"
      :role="veil.calm ? 'status' : 'alert'"
    >
      <div v-if="veil.calm" class="terminal-pane__resync">
        <AppIcon name="loading" large />
        <span>{{ t('terminal.resyncing') }}</span>
      </div>
      <div v-else class="terminal-pane__lost">
        <p class="terminal-pane__reason">{{ t(veil.message) }}</p>
        <p v-if="stillUnanswered" class="terminal-pane__unanswered">{{ t('terminal.stillUnanswered') }}</p>
        <p class="terminal-pane__frozen">{{ t('terminal.frozen') }}</p>
        <button v-if="veil.password" class="button terminal-pane__retry" type="button" @click="emit('type-password')">{{ t('key.typePassword') }}</button>
        <button v-else class="button terminal-pane__retry" type="button" :disabled="veil.retrying" @click="reconnectNow">
          {{ veil.retrying ? t('terminal.reconnecting') : t('common.retry') }}
        </button>
      </div>
    </div>
    <Teleport to="body">
      <LinkDialog v-if="offered" :address="offered.address" :host="offered.host" :alone="offered.alone" @open="launch" @close="dismissLink" />
    </Teleport>
  </div>
</template>

<style lang="scss" scoped src="./TerminalPane.scss"></style>
