<script setup>
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { paneFor } from '../panes'
import { errorKey } from '../shared/errors'
import { openTabs } from '../shared/kept'
import { tabLabel } from '../shared/names'
import { finishedTabs, stateLabelKey, tabState, waitingCount } from '../shared/states'
import { kindLabelKey } from '../shared/windows'
import { actions, fleet } from '../stores/fleet'
import AppIcon from './AppIcon.vue'
import InlineRename from './InlineRename.vue'
import KeyBar from './KeyBar.vue'
import SessionNotice from './SessionNotice.vue'
import StateMark from './StateMark.vue'

const props = defineProps({
  machine: { type: Object, required: true },
  session: { type: Object, required: true },
  activeTab: { type: String, default: '' },
  visible: { type: Boolean, default: true },
  fullscreen: { type: Boolean, default: false }
})
const emit = defineEmits(['open-menu'])
const { t } = useI18n()
const panes = ref({})
const renaming = ref('')
const busy = ref(false)
const CLOSE_GUARD_MS = 500
const SETTLE_BOUND_MS = 1000
const closing = ref(false)
const error = ref('')
const settled = ref(false)
let settleBound = null

const activePane = computed(() => panes.value[props.activeTab] || null)
const opened = computed(() => openTabs(props.session.tabs, props.activeTab, { settled: settled.value }))
const refusesNewTabs = computed(() => Boolean(fleet.status[props.machine.id]?.needs))
const root = ref(null)
const waiting = computed(() => waitingCount(fleet))
const menuLabel = computed(() => (waiting.value > 0 ? t('sessions.menuWaiting', { count: waiting.value }, waiting.value) : t('sessions.menu')))

async function seeActiveTab() {
  await nextTick()
  const tab = props.session.tabs.find((item) => item.tmuxName === props.activeTab)
  if (tab && props.visible && document.visibilityState === 'visible' && root.value?.offsetParent) {
    actions.markSeen(props.machine.id, tab)
  }
}

function settle() {
  clearTimeout(settleBound)
  settled.value = true
}

watch(() => [props.session, props.activeTab, props.visible], seeActiveTab)
watch(() => props.activeTab, settle)
onMounted(() => {
  document.addEventListener('visibilitychange', seeActiveTab)
  settleBound = setTimeout(settle, SETTLE_BOUND_MS)
  seeActiveTab()
})
onBeforeUnmount(() => {
  document.removeEventListener('visibilitychange', seeActiveTab)
  clearTimeout(settleBound)
})

function stateOf(tab) {
  return tabState(fleet, props.machine.id, tab)
}

watch(
  () => props.fullscreen,
  async () => {
    await nextTick()
    if (props.visible) {
      activePane.value?.focus?.()
    }
  }
)

function label(tab) {
  return tabLabel(tab, t(kindLabelKey(tab.kind, fleet.windows[props.machine.id])))
}

function setPane(tmuxName, instance) {
  if (instance) {
    panes.value[tmuxName] = instance
  } else {
    delete panes.value[tmuxName]
  }
}

async function run(job) {
  busy.value = true
  error.value = ''
  try {
    await job()
  } catch (err) {
    console.error(err)
    error.value = t(errorKey(err))
  }
  busy.value = false
}

function add(kind) {
  return run(() => actions.addTab(props.machine.id, props.session.name, kind))
}

async function endRename(job) {
  renaming.value = ''
  if (job) {
    await run(job)
  }
  await nextTick()
  if (document.activeElement === document.body) {
    activePane.value?.focus?.()
  }
}

function rename(tab, title) {
  return endRename(() => actions.renameTab(props.machine.id, tab.tmuxName, title))
}

async function stop(tab) {
  closing.value = true
  await run(() => actions.killTab(props.machine.id, tab.tmuxName))
  setTimeout(() => {
    closing.value = false
  }, CLOSE_GUARD_MS)
}
</script>

<template>
  <section ref="root" class="session-pane">
    <header class="session-pane__bar">
      <button class="button button--ghost button--icon session-pane__menu" type="button" :title="menuLabel" :aria-label="menuLabel" @click="emit('open-menu')">
        <AppIcon name="menu" />
        <span v-if="waiting > 0" class="session-pane__pip" aria-hidden="true"></span>
      </button>
      <div class="session-pane__tabs scroll-edge" role="tablist">
        <div v-for="tab in session.tabs" :key="tab.tmuxName" class="tab" :class="{ 'tab--active': tab.tmuxName === activeTab }">
          <InlineRename
            v-if="renaming === tab.tmuxName"
            class="tab__rename"
            :value="label(tab)"
            :label="t('sessions.renameTab')"
            :maxlength="64"
            allow-empty
            @submit="(title) => rename(tab, title)"
            @cancel="endRename()"
          />
          <button
            v-else
            class="tab__select"
            type="button"
            role="tab"
            :title="label(tab)"
            :aria-selected="tab.tmuxName === activeTab"
            @click="actions.selectTab(machine.id, session.name, tab.tmuxName)"
            @dblclick="renaming = tab.tmuxName"
          >
            <StateMark v-if="stateOf(tab)" :name="stateOf(tab)" :label-key="stateLabelKey(tab, stateOf(tab))" :finished="finishedTabs(fleet, machine.id, [tab])" />
            <span class="tab__title">{{ label(tab) }}</span>
          </button>
          <button class="tab__close" type="button" :disabled="busy || closing" :title="t('sessions.closeTab')" :aria-label="t('sessions.closeTab')" @click="stop(tab)"><AppIcon name="close" /></button>
        </div>
      </div>
      <div class="session-pane__add">
        <button class="button button--ghost button--icon" type="button" :disabled="busy || refusesNewTabs" :title="t('sessions.addTab')" :aria-label="t('sessions.addTab')" @click="add('bash')"><AppIcon name="plus" /></button>
      </div>
    </header>

    <SessionNotice v-if="visible" line />

    <p v-if="error" class="session-pane__notice error-text" role="alert">{{ error }}</p>

    <div class="session-pane__body">
      <div v-for="tab in opened" v-show="tab.tmuxName === activeTab" :key="tab.tmuxName" class="session-pane__view" role="tabpanel">
        <component
          :is="paneFor(tab)"
          :ref="(instance) => setPane(tab.tmuxName, instance)"
          :machine-id="machine.id"
          :tab="tab"
          :active="visible && tab.tmuxName === activeTab"
          @settled="settle"
        />
      </div>
    </div>

    <KeyBar
      :ctrl-armed="Boolean(activePane?.ctrlArmed)"
      @key="(sequence) => activePane?.sendKey?.(sequence)"
      @ctrl="activePane?.armCtrl?.()"
    />
  </section>
</template>

<style lang="scss" scoped src="./SessionPane.scss"></style>
