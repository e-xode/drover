<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { backend } from './backend'
import HostKeyDialog from './components/HostKeyDialog.vue'
import KeyGate from './components/KeyGate.vue'
import MachineDialog from './components/MachineDialog.vue'
import SessionPane from './components/SessionPane.vue'
import SideBar from './components/SideBar.vue'
import { resolveLocale } from './i18n'
import { errorKey } from './shared/errors'
import { useFullscreen } from './shared/useFullscreen'
import { actions, fleet, selectedSession, startPolling, stopPolling } from './stores/fleet'

const { t, locale } = useI18n()
const dialog = ref(null)
const menuOpen = ref(true)
const sidebar = ref(null)
const current = computed(selectedSession)
const {
  available: canFullscreen,
  fullscreen,
  toggle: toggleFullscreen,
  onKeyDown
} = useFullscreen({ apply: backend.windowFullscreen, userAgent: navigator.userAgent })

function openDialog(name, machine) {
  dialog.value = { name, machine: machine || null }
}

watch(
  () => fleet.settings.language,
  (language) => {
    locale.value = resolveLocale(language)
  }
)

watch(
  () => fleet.ready,
  (ready) => {
    if (ready) {
      startPolling()
    }
  }
)

onMounted(() => {
  window.addEventListener('keydown', onKeyDown, true)
  actions.start()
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
  <div v-else class="app" :class="{ 'app--menu-open': menuOpen || !current }">
    <SideBar
      ref="sidebar"
      class="app__sidebar"
      :can-fullscreen="canFullscreen"
      :fullscreen="fullscreen"
      @toggle-fullscreen="toggleFullscreen"
      @add-machine="openDialog('machine')"
      @review-host-key="(machine) => openDialog('host-key', machine)"
      @edit-machine="(machine) => openDialog('machine', machine)"
      @navigate="menuOpen = false"
    />
    <main class="app__main">
      <SessionPane
        v-if="current"
        :key="`${current.machine.id}/${current.session.name}`"
        :machine="current.machine"
        :session="current.session"
        :active-tab="current.activeTab"
        :fullscreen="fullscreen"
        @open-menu="menuOpen = true"
      />
      <p v-else class="app__empty muted">{{ t('sessions.empty') }}</p>
    </main>

    <MachineDialog
      v-if="dialog?.name === 'machine'"
      :machine="dialog.machine"
      @close="dialog = null"
      @changed="(id) => sidebar?.unfold(id)"
      @review-host-key="(machine) => openDialog('host-key', machine)"
    />
    <HostKeyDialog v-if="dialog?.name === 'host-key'" :machine="dialog.machine" @close="dialog = null" />
  </div>
</template>

<style lang="scss" scoped src="./App.scss"></style>
