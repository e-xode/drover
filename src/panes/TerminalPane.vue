<script setup>
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { FitAddon } from '@xterm/addon-fit'
import { Terminal } from '@xterm/xterm'
import { backend } from '../backend'
import { clipboardRequestHandler, clipboardWriteAllowed, isPasteShortcut, pastedImage, writeClipboard } from '../shared/clipboard'
import { errorKey, stopsRetrying, stopsTab } from '../shared/errors'
import { focusTerminal } from '../shared/focus'
import { isCopyShortcut, wordEditSequence } from '../shared/keyboard'
import { controlByte, textToBytes } from '../shared/bytes'
import { createWriteQueue } from '../shared/writeQueue'
import { actions, fleet } from '../stores/fleet'
import { frameSize, rememberFrameSize } from './frameSize'
import { createGpuRenderer } from './gpuRenderer'
import { createPaneGrid } from './paneGrid'
import { terminalOptions } from './terminalOptions'

const RETRY_DELAYS_MS = [1500, 3000, 6000, 12000]
const RESIZE_PAUSE_MS = 100
const CLOSE_STALL_MS = 2000
const CLIPBOARD_REQUEST = 52

const props = defineProps({
  machineId: { type: String, required: true },
  tab: { type: Object, required: true },
  active: { type: Boolean, default: false }
})
const { t } = useI18n()
const host = ref(null)
const state = ref('connecting')
const ctrlArmed = ref(false)
const sendingImage = ref(false)
const imageError = ref('')

let terminal = null
let fit = null
let connection = null
let observer = null
let retryTimer = null
let attempts = 0
let disposed = false
let opening = false
let started = false
let outgoing = null
let grid = null
let resizeTimer = null
let gpu = null

function send(text) {
  if (connection) {
    outgoing.push(textToBytes(text))
  }
}

function onInput(text) {
  if (ctrlArmed.value) {
    ctrlArmed.value = false
    const control = controlByte(text)
    if (control) {
      send(control)
      return
    }
  }
  send(text)
}

async function sendImage(file) {
  sendingImage.value = true
  imageError.value = ''
  try {
    const bytes = new Uint8Array(await file.arrayBuffer())
    const path = await backend.imageUpload(props.machineId, bytes)
    if (!disposed) {
      terminal.paste(`${path} `)
      focus()
    }
  } catch (err) {
    console.error(err)
    imageError.value = errorKey(err)
  }
  sendingImage.value = false
}

function onPaste(event) {
  const file = pastedImage(event.clipboardData)
  if (file) {
    event.preventDefault()
    event.stopPropagation()
    sendImage(file)
  }
}

function copySelection() {
  if (terminal.hasSelection()) {
    writeClipboard(terminal.getSelection())
  }
}

function mayWriteClipboard() {
  return clipboardWriteAllowed(props.active, host.value)
}

function onKey(event) {
  if (isCopyShortcut(event)) {
    event.preventDefault()
    if (event.type === 'keydown') {
      copySelection()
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

function resize() {
  if (!props.active || !host.value || host.value.clientWidth === 0 || gpu.isPending()) {
    return
  }
  grid.fitVisible()
}

function followFrame() {
  return !props.active && grid.followFrame()
}

async function show() {
  await gpu.attach()
  if (disposed || !props.active) {
    return
  }
  resize()
  focus()
  start()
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

async function onExit(failure) {
  connection = null
  grid.detached()
  if (disposed) {
    return
  }
  state.value = 'disconnected'
  await actions.refreshSessions(props.machineId)
  const status = fleet.status[props.machineId]
  if (disposed || stopsRetrying(failure) || stopsTab(status?.error || status?.needs, props.tab)) {
    return
  }
  if (attempts < RETRY_DELAYS_MS.length) {
    retryTimer = setTimeout(connect, RETRY_DELAYS_MS[attempts])
    attempts += 1
  }
}

async function connect() {
  clearTimeout(retryTimer)
  if (disposed || connection || opening) {
    return
  }
  opening = true
  state.value = attempts === 0 ? 'connecting' : 'reconnecting'
  let ended = false
  let opened = null
  let failure = null
  const asked = grid.current()
  try {
    opened = await backend.terminalOpen(props.machineId, props.tab.tmuxName, asked.cols, asked.rows, {
      onData(bytes) {
        attempts = 0
        terminal.write(bytes)
      },
      onExit() {
        ended = true
        if (connection === opened && opened) {
          onExit()
        }
      }
    })
  } catch (err) {
    console.error(err)
    ended = true
    failure = err
  }
  opening = false
  if (disposed || ended) {
    if (opened) {
      opened.close().catch((err) => console.error(err))
    }
    if (!disposed) {
      onExit(failure)
    }
    return
  }
  connection = opened
  outgoing = createWriteQueue((bytes) => opened.write(bytes))
  grid.attached(asked, (cols, rows) => opened.resize(cols, rows))
  state.value = 'attached'
  resize()
  followFrame()
}

async function reconnectNow() {
  attempts = 0
  await actions.reconnect(props.machineId)
  connect()
}

function focus() {
  focusTerminal(terminal)
}

onMounted(() => {
  terminal = new Terminal(terminalOptions(fleet.settings.terminal))
  fit = new FitAddon()
  terminal.loadAddon(fit)
  terminal.open(host.value)
  terminal.onData(onInput)
  terminal.attachCustomKeyEventHandler(onKey)
  terminal.onSelectionChange(copySelection)
  terminal.parser.registerOscHandler(CLIPBOARD_REQUEST, clipboardRequestHandler(mayWriteClipboard, writeClipboard))
  host.value.addEventListener('paste', onPaste, true)
  grid = createPaneGrid({ terminal, fit, frame: frameSize, remember: rememberFrameSize })
  gpu = createGpuRenderer(terminal, fleet.settings.terminal.renderer, { onLost: resize })
  observer = new ResizeObserver(resizeAfterPause)
  observer.observe(host.value)
  if (props.active) {
    show()
  } else if (followFrame()) {
    start()
  }
})

watch(
  () => props.active,
  async (active) => {
    if (!active) {
      gpu.release()
      return
    }
    await nextTick()
    if (!disposed) {
      show()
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
  clearTimeout(retryTimer)
  clearTimeout(resizeTimer)
  observer?.disconnect()
  host.value?.removeEventListener('paste', onPaste, true)
  if (connection) {
    const closing = connection
    outgoing
      .whenEmpty(CLOSE_STALL_MS)
      .then(() => closing.close())
      .catch((err) => console.error(err))
  }
  gpu?.release()
  terminal?.dispose()
})

defineExpose({
  sendKey: send,
  armCtrl() {
    ctrlArmed.value = !ctrlArmed.value
    focus()
  },
  ctrlArmed,
  focus
})
</script>

<template>
  <div class="terminal-pane">
    <div ref="host" class="terminal-pane__screen" @click="focus"></div>
    <div v-if="state === 'attached' && (sendingImage || imageError)" class="terminal-pane__status" role="status">
      <span v-if="sendingImage">{{ t('terminal.sendingImage') }}</span>
      <template v-else>
        <span class="error-text">{{ t(imageError) }}</span>
        <button class="button" type="button" @click="imageError = ''">{{ t('common.close') }}</button>
      </template>
    </div>
    <div v-if="state !== 'attached'" class="terminal-pane__status" role="status">
      <span>{{ t(`terminal.${state}`) }}</span>
      <button v-if="state === 'disconnected'" class="button" type="button" @click="reconnectNow">{{ t('terminal.reconnect') }}</button>
    </div>
  </div>
</template>

<style lang="scss" scoped src="./TerminalPane.scss"></style>
