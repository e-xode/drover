<script setup>
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { backend } from '../backend'
import { paneFor } from '../panes'
import { errorKey } from '../shared/errors'
import { lineState } from '../shared/lineState'
import { rowOpen, toggleRow } from '../shared/keyRow'
import { movedTo } from '../shared/dragGeometry'
import { moveStep } from '../shared/keyboard'
import { openTabs } from '../shared/kept'
import { paneCovered } from '../shared/overlays'
import { tabLabel } from '../shared/names'
import { draftId, holdReason, keepDraft } from '../shared/prompt'
import { keepsControl, offersSend } from '../shared/promptControl'
import { within } from '../shared/within'
import { byCreation } from '../shared/sessions'
import { finishedTabs, stateLabelKey, tabState, waitingCount } from '../shared/states'
import { useAgentControls } from '../shared/useAgentControls'
import { useBackLayer } from '../shared/useBackLayer'
import { useDictation } from '../shared/useDictation'
import { useDragSlot } from '../shared/useDragSlot'
import { useSend } from '../shared/useSend'
import { kindLabelKey } from '../shared/windows'
import { actions, fleet } from '../stores/fleet'
import AnswerKeys from './AnswerKeys.vue'
import AppIcon from './AppIcon.vue'
import InlineRename from './InlineRename.vue'
import KeyBar from './KeyBar.vue'
import PromptSpot from './PromptSpot.vue'
import SessionNotice from './SessionNotice.vue'
import StateMark from './StateMark.vue'

const STATE_READ_MS = 3000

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
const activeItem = computed(() => props.session.tabs.find((tab) => tab.tmuxName === props.activeTab))
const activeKind = computed(() => activeItem.value?.kind)
const keysOpen = computed(() => rowOpen(activeKind.value))
const tabId = (tmuxName) => draftId(props.machine.id, tmuxName)
const dictates = backend.dictates()
const opened = computed(() => openTabs(byCreation(props.session.tabs), props.activeTab, { settled: settled.value }))
const refusesNewTabs = computed(() => Boolean(fleet.status[props.machine.id]?.needs))
const root = ref(null)
const waiting = computed(() => waitingCount(fleet))
const menuLabel = computed(() => (waiting.value > 0 ? t('sessions.menuWaiting', { count: waiting.value }, waiting.value) : t('sessions.menu')))

const strip = ref(null)
const moved = ref('')
const tabIds = () => props.session.tabs.map((tab) => tab.tmuxName)
const drag = useDragSlot({
  scroller: strip,
  ids: () => tabIds().join(' '),
  onDrop: reorder,
  onSettle: (focused) => {
    if (focused?.closest('.session-pane__body')) {
      activePane.value?.focus?.()
    }
  }
})
async function reorder(names) {
  error.value = ''
  try {
    await actions.orderTabs(props.machine.id, props.session.name, names)
  } catch (err) {
    console.error(err)
    error.value = t(errorKey(err))
  }
}

async function shift(event, tab) {
  const step = moveStep(event)
  if (!step) {
    return
  }
  event.preventDefault()
  const names = tabIds()
  const from = names.indexOf(tab.tmuxName)
  const to = from + step
  if (to < 0 || to >= names.length) {
    return
  }
  moved.value = t('sessions.tabMoved', { tab: label(tab), position: to + 1, count: names.length })
  reorder(movedTo(names, from, to))
  await nextTick()
  const button = strip.value?.querySelector(`[data-drag-id="${CSS.escape(tab.tmuxName)}"] .tab__select`)
  button?.focus()
  button?.scrollIntoView({ block: 'nearest', inline: 'nearest' })
}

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

function sendKey(sequence) {
  activePane.value?.sendKey?.(sequence)
}

function toggleKeys() {
  if (!toggleRow(activeKind.value)) {
    activePane.value?.disarmCtrl?.()
  }
}

async function readState(machineId, tmuxName) {
  await actions.refreshSessions(machineId)
  await nextTick()
  const tab = props.session.tabs.find((item) => item.tmuxName === tmuxName)
  return holdReason(fleet.status[machineId]?.state, tab)
}

async function readHold(tmuxName) {
  if (props.session.tabs.find((item) => item.tmuxName === tmuxName)?.kind === 'bash') {
    return ''
  }
  return within(readState(props.machine.id, tmuxName), STATE_READ_MS, 'unread')
}

function report(key) {
  error.value = key ? t(key) : ''
}

const controls = useAgentControls({
  tabId: () => tabId(props.activeTab),
  state: () => lineState(activeItem.value),
  send: sendKey,
  spot: () => activePane.value?.spot
})
const { waiting: asks, answering, marked, lingering } = controls
const shownTab = () => (props.visible && !paneCovered.value ? tabId(props.activeTab) : '')
const {
  listening,
  recording,
  ending,
  listen,
  stop: stopDictation,
  cancel: cancelDictation,
  keeps,
  delivers
} = useDictation({
  dictate: (events) => backend.dictate(fleet.settings.language, events),
  halt: () => backend.dictationStop(),
  drop: () => backend.dictationCancel(),
  shown: shownTab,
  readHold,
  panes: () => panes.value,
  scope: () => `${props.machine.id}/${props.session.name}`,
  tabs: () => props.session.tabs,
  idOf: tabId,
  status: () => fleet.status[props.machine.id],
  report
})
useBackLayer(() => recording.value, cancelDictation)
const { sending, submit } = useSend({
  readHold,
  panes: () => panes.value,
  tabs: () => props.session.tabs,
  shown: () => (listening.value ? '' : shownTab()),
  report
})
const sendable = computed(() => Boolean(activePane.value?.sendable))
const paired = computed(() => offersSend(activeKind.value) && (recording.value || ending.value || delivers(props.activeTab) || Boolean(activePane.value?.offering)))
const spot = computed(() => lingering.value || activePane.value?.spot)
const kept = computed(() => keeps(props.activeTab))

async function stop(tab) {
  closing.value = true
  await run(async () => {
    await actions.killTab(props.machine.id, tab.tmuxName)
    keepDraft(draftId(props.machine.id, tab.tmuxName), '')
  })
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
      <div
        ref="strip"
        class="session-pane__tabs scroll-edge"
        role="tablist"
        @click.capture="drag.filterClick"
      >
        <span class="session-pane__slot" data-drag-slot aria-hidden="true"></span>
        <div
          v-for="tab in session.tabs"
          :key="tab.tmuxName"
          class="tab"
          :class="{ 'tab--active': tab.tmuxName === activeTab }"
          :data-drag-id="tab.tmuxName"
          @pointerdown="drag.start"
        >
          <InlineRename
            v-if="renaming === tab.tmuxName"
            class="tab__rename"
            data-drag-block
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
            @keydown="(event) => shift(event, tab)"
          >
            <StateMark v-if="stateOf(tab)" :name="stateOf(tab)" :label-key="stateLabelKey(tab, stateOf(tab))" :finished="finishedTabs(fleet, machine.id, [tab])" />
            <span class="tab__title">{{ label(tab) }}</span>
          </button>
          <button class="tab__close" data-drag-block type="button" :disabled="busy || closing" :title="t('sessions.closeTab')" :aria-label="t('sessions.closeTab')" @click="stop(tab)"><AppIcon name="close" /></button>
        </div>
      </div>
      <span class="visually-hidden" aria-live="polite">{{ moved }}</span>
      <div class="session-pane__add">
        <button class="button button--ghost button--icon" type="button" :disabled="busy || refusesNewTabs" :title="t('sessions.addTab')" :aria-label="t('sessions.addTab')" @click="add('bash')"><AppIcon name="plus" /></button>
      </div>
      <button class="button button--ghost button--icon session-pane__keys" :class="{ 'session-pane__keys--open': keysOpen }" type="button" :aria-expanded="keysOpen" :title="t('prompt.keys')" :aria-label="t('prompt.keys')" @mousedown.prevent @click="toggleKeys">
        <AppIcon name="keyboard" />
        <span v-if="marked" class="session-pane__pip" role="status" :aria-label="t('states.waiting')"></span>
      </button>
    </header>

    <SessionNotice v-if="visible" line />

    <p v-if="error" class="session-pane__notice error-text" role="alert">{{ error }}</p>
    <p v-if="kept" class="session-pane__notice muted" role="status">{{ t('prompt.kept') }}</p>

    <div class="session-pane__body">
      <div v-for="tab in opened" v-show="tab.tmuxName === activeTab" :key="tab.tmuxName" class="session-pane__view" role="tabpanel">
        <component
          :is="paneFor(tab)"
          :ref="(instance) => setPane(tab.tmuxName, instance)"
          :machine-id="machine.id"
          :tab="tab"
          :active="visible && tab.tmuxName === activeTab"
          :wide="tab.tmuxName === activeTab && paired"
          @settled="settle"
        />
      </div>
      <PromptSpot
        v-if="dictates && keepsControl({ listening, asks, lingering, covered: paneCovered })"
        :spot="spot"
        :listening="listening"
        :recording="recording"
        :frozen="Boolean(lingering)"
        :paired="paired"
        :sendable="sendable"
        :sending="sending"
        @dictate="listen(activeTab)"
        @stop="stopDictation"
        @send="submit(activeTab)"
      />
    </div>

    <AnswerKeys v-if="answering" @key="controls.press" />

    <KeyBar
      v-if="keysOpen"
      :ctrl-armed="Boolean(activePane?.ctrlArmed)"
      @key="sendKey"
      @ctrl="activePane?.armCtrl?.()"
      @keyboard="activePane?.openKeyboard?.()"
    />
  </section>
</template>

<style lang="scss" scoped src="./SessionPane.scss"></style>
