<script setup>
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { backend } from './backend'
import BaseDialog from './components/BaseDialog.vue'
import ColumnEdge from './components/ColumnEdge.vue'
import DeleteSessionDialog from './components/DeleteSessionDialog.vue'
import DemoBanner from './components/DemoBanner.vue'
import DeviceKeyDialog from './components/DeviceKeyDialog.vue'
import GateCard from './components/GateCard.vue'
import HostKeyDialog from './components/HostKeyDialog.vue'
import KeyGate from './components/KeyGate.vue'
import MachineDialog from './components/MachineDialog.vue'
import SessionPane from './components/SessionPane.vue'
import SettingsDialog from './components/SettingsDialog.vue'
import SideBar from './components/SideBar.vue'
import ThemeEditor from './components/ThemeEditor.vue'
import TipLayer from './components/TipLayer.vue'
import { resolveLocale } from './i18n'
import { demo, enterDemo, quitDemo } from './shared/demo'
import { errorKey } from './shared/errors'
import { isHidden } from './shared/hidden'
import { keptSessions } from './shared/kept'
import { isKeychainSilent } from './shared/keys'
import { selectionKey } from './shared/names'
import { currentNotice } from './shared/notices'
import { movingStates } from './shared/states'
import { applyAppearance } from './shared/theme'
import { CUSTOM } from './shared/themes'
import { SCREEN_LAYER, useBackLayer } from './shared/useBackLayer'
import { useFullscreen } from './shared/useFullscreen'
import { useCover } from './shared/overlays'
import { useNarrow } from './shared/useNarrow'
import { useNoticeTimer } from './shared/useNoticeTimer'
import { useWindowPulse } from './shared/usePulse'
import { actions, fleet, findSession, startPolling, stopPolling } from './stores/fleet'

const { t, locale } = useI18n()
const keychainSilent = computed(() => isKeychainSilent(fleet.startupError) && Boolean(fleet.keyError))
const dialog = ref(null)
const editingColours = ref(false)
const menuOpen = ref(true)
const sidebar = ref(null)
const columnElement = () => sidebar.value?.$el
const recent = ref([])
const kept = computed(() =>
  keptSessions({
    shown: fleet.selection,
    recent: recent.value,
    find: ({ machineId, session }) => findSession(machineId, session),
    keeps: keepsHidden,
    aside: ({ machineId, session }) => isHidden(fleet, machineId, session)
  }).map((item) => ({ ...item, key: selectionKey(item.machineId, item.name) }))
)
const panes = computed(() => [...kept.value].sort((one, other) => one.key.localeCompare(other.key)))
const current = computed(() => kept.value.find((item) => item.visible) || null)
const {
  available: canFullscreen,
  fullscreen,
  toggle: toggleFullscreen,
  onKeyDown
} = useFullscreen({ apply: backend.windowFullscreen, userAgent: navigator.userAgent })

const narrow = useNarrow()
useCover(() => narrow.value && (menuOpen.value || !current.value))
useBackLayer(() => Boolean(demo), leaveDemonstration, SCREEN_LAYER)
useBackLayer(
  () => narrow.value && Boolean(current.value) && !menuOpen.value && !editingColours.value,
  () => (menuOpen.value = true),
  SCREEN_LAYER
)

useWindowPulse(computed(() => movingStates(fleet, currentNotice(fleet)?.state)))
useNoticeTimer(() => fleet.notices, actions.closeNotice)

function keepsHidden(machineId) {
  return fleet.status[machineId]?.state !== 'error' && (fleet.key.state === 'ready' || fleet.keySkipped)
}

async function leaveDemonstration() {
  if (fullscreen.value) {
    await toggleFullscreen()
  }
  await quitDemo(backend)
}

async function tryDemo() {
  if (fullscreen.value) {
    await toggleFullscreen()
  }
  stopPolling()
  if (!(await enterDemo(backend, { ...fleet.settings, system: fleet.key.system }))) {
    startPolling()
  }
}

function openDialog(name, machine, options = {}) {
  editingColours.value = false
  dialog.value = { name, machine: machine || null, ...options }
}

async function backToSettingsButton() {
  await nextTick()
  sidebar.value?.focusSettings()
}

function closeSettings() {
  dialog.value = null
  backToSettingsButton()
}

function editColours() {
  dialog.value = null
  menuOpen.value = false
  editingColours.value = true
}

function closeColours() {
  editingColours.value = false
  backToSettingsButton()
}

watch(
  () => kept.value.map((item) => item.key).join(' '),
  () => {
    recent.value = kept.value.map(({ machineId, name }) => ({ machineId, session: name }))
  }
)

watch(
  () => fleet.settings.language,
  (language) => {
    locale.value = resolveLocale(language)
  }
)

watch(
  () => fleet.appearance,
  (appearance) => applyAppearance(appearance)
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
  <DemoBanner v-if="demo" @leave="leaveDemonstration" />
  <p v-if="!fleet.ready" class="app__loading muted">{{ t('app.loading') }}</p>
  <GateCard v-else-if="fleet.startupError && !keychainSilent" :title="fleet.keyError ? t('key.dialogTitle') : ''">
    <div class="app__failure" role="alert">
      <p class="error-text">{{ t(errorKey(fleet.startupError)) }}</p>
      <code v-if="fleet.startupError.code === 'config_invalid'" class="code-block">{{ fleet.startupError.message }}</code>
      <p v-else class="muted">{{ t('key.storeUnavailable') }}</p>
    </div>
    <div class="app__actions">
      <button class="button" type="button" @click="actions.start()">{{ t('common.retry') }}</button>
      <button v-if="fleet.keyError" class="button button--ghost app__skip" type="button" @click="actions.skipKey()">{{ t('key.continueWithout') }}</button>
    </div>
  </GateCard>
  <KeyGate v-else-if="keychainSilent || (fleet.key.state !== 'ready' && !fleet.keySkipped)" @try-demo="tryDemo" />
  <div v-else class="app" :class="{ 'app--menu-open': menuOpen || !current, 'app--demo': demo }">
    <SideBar
      ref="sidebar"
      class="app__sidebar"
      :can-fullscreen="canFullscreen"
      :fullscreen="fullscreen"
      @toggle-fullscreen="toggleFullscreen"
      @try-demo="tryDemo"
      @add-machine="openDialog('machine')"
      @open-settings="openDialog('settings')"
      @review-host-key="(machine) => openDialog('host-key', machine)"
      @edit-machine="(machine) => openDialog('machine', machine)"
      @set-up-key="openDialog('device-key')"
      @delete-session="(session) => (dialog = { name: 'delete-session', session })"
      @navigate="menuOpen = false"
    />
    <ColumnEdge :column="columnElement" />
    <main class="app__main">
      <SessionPane
        v-for="pane in panes"
        v-show="pane.visible"
        :key="pane.key"
        :machine="pane.machine"
        :session="pane.session"
        :active-tab="pane.activeTab"
        :visible="pane.visible"
        :fullscreen="fullscreen"
        @open-menu="menuOpen = true"
        @set-up-replies="(machine) => openDialog('machine', machine, { hooks: true })"
        @edit-machine="(machine) => openDialog('machine', machine)"
      />
      <p v-if="!current" class="app__empty muted">{{ t('sessions.empty') }}</p>
    </main>

    <MachineDialog
      v-if="dialog?.name === 'machine'"
      :machine="dialog.machine"
      :hooks="dialog.hooks"
      @close="dialog = null"
      @changed="(id) => sidebar?.unfold(id)"
      @review-host-key="(machine) => openDialog('host-key', machine)"
    />
    <SettingsDialog v-if="dialog?.name === 'settings'" :can-fullscreen="canFullscreen" @close="closeSettings" @edit-colours="editColours" @try-demo="tryDemo" />
    <ThemeEditor v-if="editingColours && fleet.appearance.name === CUSTOM" @close="closeColours" />
    <DeviceKeyDialog v-if="dialog?.name === 'device-key'" @close="dialog = null" />
    <BaseDialog v-if="fleet.keyRefusal" :title="t('key.dialogTitle')" @close="actions.dismissKeyRefusal()">
      <p class="app__refusal" role="alert">{{ t(errorKey(fleet.keyRefusal)) }}</p>
      <template #actions>
        <button class="button" type="button" @click="actions.dismissKeyRefusal()">{{ t('common.close') }}</button>
      </template>
    </BaseDialog>
    <HostKeyDialog v-if="dialog?.name === 'host-key'" :machine="dialog.machine" @close="dialog = null" />
    <DeleteSessionDialog v-if="dialog?.name === 'delete-session'" :session="dialog.session" @close="dialog = null" />
  </div>
  <TipLayer />
</template>

<style lang="scss" scoped src="./App.scss"></style>
