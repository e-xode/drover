<script setup>
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { FitAddon } from '@xterm/addon-fit'
import { Terminal } from '@xterm/xterm'
import { backend } from '../backend'
import { controlByte, textToBytes } from '../shared/bytes'
import { actions, fleet } from '../stores/fleet'
import { terminalOptions } from './terminalOptions'

const RETRY_DELAYS_MS = [1500, 3000, 6000, 12000]

const props = defineProps({
  machineId: { type: String, required: true },
  tab: { type: Object, required: true },
  active: { type: Boolean, default: false }
})
const { t } = useI18n()
const host = ref(null)
const state = ref('connecting')
const ctrlArmed = ref(false)

let terminal = null
let fit = null
let connection = null
let observer = null
let retryTimer = null
let attempts = 0
let disposed = false
let opening = false

function send(text) {
  if (connection) {
    connection.write(textToBytes(text)).catch((err) => console.error(err))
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

function resize() {
  if (!props.active || !host.value || host.value.clientWidth === 0) {
    return
  }
  fit.fit()
  if (connection) {
    connection.resize(terminal.cols, terminal.rows).catch((err) => console.error(err))
  }
}

async function onExit() {
  connection = null
  if (disposed) {
    return
  }
  state.value = 'disconnected'
  await actions.refreshSessions(props.machineId)
  if (disposed) {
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
  try {
    opened = await backend.terminalOpen(props.machineId, props.tab.tmuxName, terminal.cols, terminal.rows, {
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
  }
  opening = false
  if (disposed || ended) {
    if (opened) {
      opened.close().catch((err) => console.error(err))
    }
    if (!disposed) {
      onExit()
    }
    return
  }
  connection = opened
  state.value = 'attached'
  resize()
}

function reconnectNow() {
  attempts = 0
  connect()
}

function focus() {
  terminal?.focus()
}

onMounted(() => {
  terminal = new Terminal(terminalOptions(fleet.settings.terminal))
  fit = new FitAddon()
  terminal.loadAddon(fit)
  terminal.open(host.value)
  terminal.onData(onInput)
  observer = new ResizeObserver(resize)
  observer.observe(host.value)
  if (props.active) {
    fit.fit()
    focus()
  }
  connect()
})

watch(
  () => props.active,
  async (active) => {
    if (active) {
      await nextTick()
      resize()
      focus()
    }
  }
)

onBeforeUnmount(() => {
  disposed = true
  clearTimeout(retryTimer)
  observer?.disconnect()
  if (connection) {
    connection.close().catch((err) => console.error(err))
  }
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
    <div v-if="state !== 'attached'" class="terminal-pane__status" role="status">
      <span>{{ t(`terminal.${state}`) }}</span>
      <button v-if="state === 'disconnected'" class="button" type="button" @click="reconnectNow">{{ t('terminal.reconnect') }}</button>
    </div>
  </div>
</template>

<style lang="scss" scoped src="./TerminalPane.scss"></style>
