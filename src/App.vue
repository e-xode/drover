<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { backend } from './backend'
import FocusIcon from './components/FocusIcon.vue'
import HostKeyDialog from './components/HostKeyDialog.vue'
import KeyGate from './components/KeyGate.vue'
import MachineDialog from './components/MachineDialog.vue'
import MachineKeyDialog from './components/MachineKeyDialog.vue'
import SessionDialog from './components/SessionDialog.vue'
import SessionPane from './components/SessionPane.vue'
import SideBar from './components/SideBar.vue'
import { resolveLocale } from './i18n'
import { errorKey } from './shared/errors'
import { isFocusShortcut } from './shared/keyboard'
import { actions, fleet, selectedSession, startPolling, stopPolling } from './stores/fleet'

const { t, locale } = useI18n()
const dialog = ref(null)
const menuOpen = ref(true)
const current = computed(selectedSession)
const focused = ref(false)

async function setFocused(on) {
  focused.value = on && Boolean(current.value)
  try {
    await backend.windowFullscreen(focused.value)
  } catch (err) {
    console.error(err)
  }
}

function onKeyDown(event) {
  if (isFocusShortcut(event)) {
    event.preventDefault()
    event.stopPropagation()
    setFocused(!focused.value)
  }
}

watch(current, (session) => {
  if (focused.value && !session) {
    setFocused(false)
  }
})

function openDialog(name, machine) {
  dialog.value = { name, machine: machine || null }
}

watch(
  () => fleet.settings.language,
  (language) => {
    locale.value = resolveLocale(language)
  }
)

onMounted(async () => {
  window.addEventListener('keydown', onKeyDown, true)
  await actions.start()
  startPolling()
})
onBeforeUnmount(() => {
  window.removeEventListener('keydown', onKeyDown, true)
  stopPolling()
})
</script>

<template>
  <p v-if="!fleet.ready" class="app__loading muted">{{ t('app.loading') }}</p>
  <div v-else-if="fleet.startupError" class="app__loading" role="alert">
    <p class="error-text">{{ t(errorKey(fleet.startupError)) }}</p>
    <code v-if="fleet.startupError.code === 'config_invalid'" class="code-block">{{ fleet.startupError.message }}</code>
    <p v-else class="muted">{{ t('key.storeUnavailable') }}</p>
    <button class="button" type="button" @click="actions.start()">{{ t('common.retry') }}</button>
  </div>
  <KeyGate v-else-if="fleet.key.state !== 'ready'" />
  <div v-else class="app" :class="{ 'app--menu-open': menuOpen || !current, 'app--focus': focused }">
    <SideBar
      class="app__sidebar"
      @add-machine="openDialog('machine')"
      @new-session="(machine) => openDialog('session', machine)"
      @review-host-key="(machine) => openDialog('host-key', machine)"
      @choose-key="(machine) => openDialog('machine-key', machine)"
      @navigate="menuOpen = false"
    />
    <main class="app__main">
      <SessionPane
        v-if="current"
        :key="`${current.machine.id}/${current.session.name}`"
        :machine="current.machine"
        :session="current.session"
        :active-tab="current.activeTab"
        :focused="focused"
        @open-menu="menuOpen = true"
        @focus-mode="setFocused(true)"
      />
      <p v-else class="app__empty muted">{{ t('sessions.empty') }}</p>
    </main>
    <button v-if="focused" class="button app__leave-focus" type="button" :title="t('focus.leave')" :aria-label="t('focus.leave')" @click="setFocused(false)">
      <FocusIcon leaving />
    </button>

    <MachineDialog v-if="dialog?.name === 'machine'" @close="dialog = null" />
    <SessionDialog v-if="dialog?.name === 'session'" :machine="dialog.machine" @close="dialog = null" />
    <MachineKeyDialog v-if="dialog?.name === 'machine-key'" :machine="dialog.machine" @close="dialog = null" />
    <HostKeyDialog v-if="dialog?.name === 'host-key'" :machine="dialog.machine" @close="dialog = null" />
  </div>
</template>

<style lang="scss" scoped src="./App.scss"></style>
