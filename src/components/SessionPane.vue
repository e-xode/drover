<script setup>
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { backend } from '../backend'
import { resolveLocale } from '../i18n'
import { paneFor } from '../panes'
import { aloud } from '../shared/aloud'
import { cues } from '../shared/cues'
import { spokenLanguage } from '../shared/dictationLanguage'
import { errorKey } from '../shared/errors'
import { readingWay } from '../shared/interrupting'
import { lineState } from '../shared/lineState'
import { rowOpen, toggleRow } from '../shared/keyRow'
import { movedTo } from '../shared/dragGeometry'
import { moveStep } from '../shared/keyboard'
import { openTabs } from '../shared/kept'
import { listeningDestination, readListeningAsked, writeListeningAsked } from '../shared/listeningAsked'
import { paneCovered, useCover } from '../shared/overlays'
import { tabLabel } from '../shared/names'
import { createHoldRead } from '../shared/holdRead'
import { draftId, keepDraft } from '../shared/prompt'
import { offersSend } from '../shared/promptControl'
import { createRoundTrip } from '../shared/roundTrip'
import { byCreation } from '../shared/sessions'
import { audible, withStartSound } from '../shared/sounds'
import { finishedTabs, stateLabelKey, tabState, waitingCount } from '../shared/states'
import { useAgentControls } from '../shared/useAgentControls'
import { useBackLayer } from '../shared/useBackLayer'
import { useDictation } from '../shared/useDictation'
import { useDragSlot } from '../shared/useDragSlot'
import { useFreeListening } from '../shared/useFreeListening'
import { useSend } from '../shared/useSend'
import { useSpokenReplies } from '../shared/useSpokenReplies'
import { useTabStrip } from '../shared/useTabStrip'
import { dictatesWith, hostOf, onServer } from '../shared/voice'
import { voiceOut } from '../shared/voiceOut'
import { kindLabelKey } from '../shared/windows'
import { actions, fleet } from '../stores/fleet'
import AppIcon from './AppIcon.vue'
import ControlBar from './ControlBar.vue'
import FreeListeningDialog from './FreeListeningDialog.vue'
import InlineRename from './InlineRename.vue'
import KeptNotice from './KeptNotice.vue'
import KeyBar from './KeyBar.vue'
import SessionNotice from './SessionNotice.vue'
import StateMark from './StateMark.vue'
import TabList from './TabList.vue'

const props = defineProps({
  machine: { type: Object, required: true },
  session: { type: Object, required: true },
  activeTab: { type: String, default: '' },
  visible: { type: Boolean, default: true },
  fullscreen: { type: Boolean, default: false }
})
const emit = defineEmits(['open-menu', 'set-up-replies', 'edit-machine'])
const { t } = useI18n()
const panes = ref({})
const renaming = ref('')
const busy = ref(false)
const CLOSE_GUARD_MS = 500
const SETTLE_BOUND_MS = 1000
const FADE_STEPS = 4
const coarse = window.matchMedia('(pointer: coarse)').matches
const closing = ref(false)
const error = ref('')
const settled = ref(false)
let settleBound = null

const activePane = computed(() => panes.value[props.activeTab] || null)
const activeItem = computed(() => props.session.tabs.find((tab) => tab.tmuxName === props.activeTab))
const activeKind = computed(() => activeItem.value?.kind)
const keysOpen = computed(() => rowOpen(activeKind.value))
const tabId = (tmuxName) => draftId(props.machine.id, tmuxName)
const dictates = computed(() => dictatesWith(fleet.voice))
const server = computed(() => onServer(fleet.voice))
const desk = computed(() => !coarse && dictates.value && offersSend(activeKind.value))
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

const held = createHoldRead({
  machineId: () => props.machine.id,
  tabs: () => props.session.tabs,
  refresh: (machineId) => actions.refreshSessions(machineId),
  status: (machineId) => fleet.status[machineId],
  reportedBefore: (machineId, tmuxName) => actions.reportsStates(machineId, tmuxName)
})

function report(key) {
  error.value = key ? t(key) : ''
}

const shownTab = () => (props.visible && !paneCovered.value ? tabId(props.activeTab) : '')
const language = () => spokenLanguage(fleet.dictationLanguage, fleet.settings.language)
const {
  listening,
  recording,
  ending,
  listen,
  accept,
  hear,
  stop: stopDictation,
  cancel: cancelDictation,
  keptFor,
  discard,
  delivers,
  abandon,
  hasTyped
} = useDictation({
  dictate: (events) => backend.dictate(language(), events, fleet.dictationLimits),
  halt: () => backend.dictationStop(),
  drop: () => backend.dictationCancel(),
  shown: shownTab,
  ...held,
  panes: () => panes.value,
  scope: () => `${props.machine.id}/${props.session.name}`,
  tabs: () => props.session.tabs,
  idOf: tabId,
  status: () => fleet.status[props.machine.id],
  report,
  batch: () => server.value
})
useBackLayer(() => recording.value, cancelDictation)
const controls = useAgentControls({
  tabId: () => tabId(props.activeTab),
  state: () => lineState(activeItem.value),
  send: sendKey,
  busy: () => listening.value
})
const { waiting: asks, answering, marked } = controls
const { sending, submit } = useSend({
  ...held,
  panes: () => panes.value,
  shown: () => (listening.value ? '' : shownTab()),
  report
})
const tabNamed = (tmuxName) => props.session.tabs.find((tab) => tab.tmuxName === tmuxName)
const asking = ref('')
const trip = createRoundTrip(actions.noteTimes)
const free = useFreeListening({
  listen: (events, options) => backend.listenFreely(language(), trip.heard(events), { ...options, silence: fleet.dictationLimits.free }),
  goesOn: () => server.value,
  noted: actions.noteReading,
  halt: (over) => backend.listenFreelyStop(over),
  hush: (milliseconds) => backend.listenFreelyHush(milliseconds),
  watchAway: (left) => backend.watchMinimised(left),
  play: audible(cues.play, () => fleet.sounds),
  rest: cues.rest,
  accept,
  hear,
  submit: trip.submit(submit),
  abandon,
  typed: hasTyped,
  panes: () => panes.value,
  shown: shownTab,
  idOf: tabId,
  kindOf: (tmuxName) => tabNamed(tmuxName)?.kind,
  waits: (tmuxName) => lineState(tabNamed(tmuxName)) === 'waiting',
  busy: () => listening.value,
  muted: () => aloud.sounding.value,
  destination: () => `${fleet.voice.transcriber} ${fleet.voice.address}`,
  keptFor,
  report
})
const { awake, phase: listeningPhase, transcribing, sending: freeSending } = free
watch(awake, () => trip.end())
onBeforeUnmount(() => trip.end())
const awakeHere = computed(() => awake.value !== '' && awake.value === props.activeTab)
const PHRASES = ['waiting', 'code', 'table', 'rest']
const {
  speaking,
  notice: replyNotice,
  hush: hushVoice
} = useSpokenReplies({
  free,
  shown: shownTab,
  idOf: tabId,
  tabNamed,
  attached: (tmuxName) => Boolean(panes.value[tmuxName]?.attached),
  listed: () => fleet.status[props.machine.id],
  selected: () => (props.visible ? tabId(props.activeTab) : ''),
  speaker: () => fleet.speech.voice,
  reply: trip.reply(
    (tmuxName, action) => backend.tabReply(props.machine.id, tmuxName, action),
    (tmuxName) => panes.value[tmuxName]?.doneAt?.() ?? null
  ),
  hooks: () => actions.listHooks(props.machine.id),
  voice: trip.voice(voiceOut),
  interrupting: () => fleet.interrupting,
  output: () => actions.readOutput(),
  noted: actions.noteReading,
  hold: aloud.hold,
  locale: () => resolveLocale(language()),
  phrases: (locale) => Object.fromEntries(PHRASES.map((name) => [name, t(`replies.${name}`, {}, { locale })])),
  report
})
const repliesSpoken = (tmuxName) => fleet.speech.voice !== 'off' && tabNamed(tmuxName)?.kind === 'claude'
const repliesWatched = computed(() => readingWay(fleet.interrupting, fleet.speech.voice, fleet.output) === 'watch')
watch(
  () => asking.value && fleet.interrupting.on,
  (on) => on && actions.readOutput().catch((err) => console.error(err))
)
const hearing = computed(() => listeningPhase.value === 'listening' || freeSending.value)

function dictateOnDemand() {
  const tmuxName = props.activeTab
  return withStartSound(cues, fleet.sounds, (began) => listen(tmuxName, { began }), () => awake.value, backend.listenFreelyHush)
}

const answerRow = computed(() => !coarse.value && dictates.value && Boolean(activePane.value?.answerRow))
const holds = computed(() => dictates.value && offersSend(activeKind.value) && !answerRow.value)

async function backToTerminal() {
  asking.value = ''
  if (coarse) {
    return
  }
  await nextTick()
  activePane.value?.focus?.()
}

const spokenTo = () => (server.value ? hostOf(fleet.voice.address) : '')

function listenOn(tmuxName) {
  writeListeningAsked(listeningDestination(spokenTo()))
  cues.wake()
  if (fleet.speech.voice === 'server') {
    voiceOut.wake()
  }
  free.start(tmuxName)
  backToTerminal()
}

function holdMic() {
  if (readListeningAsked(listeningDestination(spokenTo()))) {
    listenOn(props.activeTab)
  } else {
    asking.value = props.activeTab
  }
}

watch(() => fleet.voice.transcriber, cancelDictation)

watch(() => props.visible, () => (asking.value = ''))

const unplaced = computed(() => Boolean(activePane.value?.unplaced))
const sendable = computed(() => !(awakeHere.value && freeSending.value) && (unplaced.value || Boolean(activePane.value?.sendable)))
const paired = computed(() => offersSend(activeKind.value) && (recording.value || ending.value || awakeHere.value || delivers(props.activeTab) || Boolean(activePane.value?.offering)))
const frozen = computed(() => (asks.value && !answerRow.value) || paneCovered.value || !activePane.value?.ready)
const keptReason = computed(() => keptFor(props.activeTab))

const listed = ref(false)
const listShown = () => listed.value && props.visible
const tabStrip = useTabStrip({
  strip,
  ids: tabIds,
  active: () => props.activeTab,
  visible: () => props.visible,
  waits: (tmuxName) => props.session.tabs.some((tab) => tab.tmuxName === tmuxName && stateOf(tab) === 'waiting')
})
const { edges, hiddenWaiting } = tabStrip
const countLabel = computed(() => {
  const count = props.session.tabs.length
  return t(hiddenWaiting.value ? 'sessions.tabListWaiting' : 'sessions.tabList', { count })
})
const listRows = computed(() =>
  props.session.tabs.map((tab) => {
    const state = stateOf(tab)
    return {
      id: tab.tmuxName,
      label: label(tab),
      active: tab.tmuxName === props.activeTab,
      state,
      stateLabelKey: state ? stateLabelKey(tab, state) : '',
      finished: finishedTabs(fleet, props.machine.id, [tab])
    }
  })
)

function closeList() {
  listed.value = false
}

useCover(listShown)
useBackLayer(listShown, closeList)
watch(() => props.visible, closeList)

function choose(tmuxName) {
  closeList()
  actions.selectTab(props.machine.id, props.session.name, tmuxName)
}

function addFromList() {
  closeList()
  add('bash')
}

function stopListed(tmuxName) {
  const tab = props.session.tabs.find((item) => item.tmuxName === tmuxName)
  if (tab) {
    stop(tab)
  }
}

function stopFromStrip(tab) {
  if (tabStrip.closes()) {
    stop(tab)
  }
}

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
      <button class="button button--ghost button--icon session-pane__menu" type="button" :data-tip="menuLabel" :aria-label="menuLabel" @click="emit('open-menu')">
        <AppIcon name="menu" />
        <span v-if="waiting > 0" class="session-pane__pip" aria-hidden="true"></span>
      </button>
      <div class="session-pane__strip">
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
              :data-tip="label(tab)"
              :aria-selected="tab.tmuxName === activeTab"
              @click="actions.selectTab(machine.id, session.name, tab.tmuxName)"
              @dblclick="renaming = tab.tmuxName"
              @keydown="(event) => shift(event, tab)"
            >
              <span v-if="awake === tab.tmuxName" class="tab__ear" :class="{ 'tab__ear--hearing': hearing }" role="img" :aria-label="t(hearing ? 'listening.on' : 'listening.paused')"><AppIcon name="mic" /></span>
              <StateMark v-if="stateOf(tab)" :name="stateOf(tab)" :label-key="stateLabelKey(tab, stateOf(tab))" :finished="finishedTabs(fleet, machine.id, [tab])" />
              <span class="tab__title">{{ label(tab) }}</span>
            </button>
            <button class="tab__close" data-drag-block type="button" :disabled="busy || closing" :data-tip="t('sessions.closeTab')" :aria-label="t('sessions.closeTab')" @click="stopFromStrip(tab)"><AppIcon name="close" /></button>
          </div>
        </div>
        <span v-if="edges.left" class="session-pane__fade session-pane__fade--left" aria-hidden="true"><span v-for="step in FADE_STEPS" :key="step" class="session-pane__fade-step"></span></span>
        <span v-if="edges.right" class="session-pane__fade session-pane__fade--right" aria-hidden="true"><span v-for="step in FADE_STEPS" :key="step" class="session-pane__fade-step"></span></span>
      </div>
      <span class="visually-hidden" aria-live="polite">{{ moved }}</span>
      <div class="session-pane__add">
        <button class="button button--ghost button--icon" type="button" :disabled="busy || refusesNewTabs" :data-tip="t('sessions.addTab')" :aria-label="t('sessions.addTab')" @click="add('bash')"><AppIcon name="plus" /></button>
      </div>
      <button class="button button--ghost session-pane__count" :class="{ 'session-pane__count--open': listed }" type="button" :aria-expanded="listed" :data-tip="countLabel" :aria-label="countLabel" @mousedown.prevent @click="listed = !listed">
        <span class="session-pane__total">{{ session.tabs.length }}</span>
        <AppIcon name="chevron" />
        <span v-if="hiddenWaiting" class="session-pane__pip" aria-hidden="true"></span>
      </button>
    </header>

    <div class="session-pane__rest">
      <SessionNotice v-if="visible" line />

      <p v-if="error" class="session-pane__notice error-text" role="alert">{{ error }}</p>
      <KeptNotice v-if="keptReason" :key="activeTab" class="session-pane__notice" :reason="keptReason" @discard="discard(activeTab)" />
      <div v-if="replyNotice && awakeHere && !error && !keptReason" class="session-pane__notice" role="status">
        <span class="session-pane__told">{{ t(`replies.${replyNotice}`) }}</span>
        <button v-if="replyNotice === 'setup'" class="button" type="button" @click="emit('set-up-replies', machine)">{{ t('replies.setUp') }}</button>
      </div>

      <div class="session-pane__body">
        <div v-for="tab in opened" v-show="tab.tmuxName === activeTab" :key="tab.tmuxName" class="session-pane__view" role="tabpanel">
          <component
            :is="paneFor(tab)"
            :ref="(instance) => setPane(tab.tmuxName, instance)"
            :machine-id="machine.id"
            :tab="tab"
            :active="visible && tab.tmuxName === activeTab"
            @settled="settle"
            @type-password="emit('edit-machine', machine)"
          />
        </div>
      </div>

      <KeyBar
        v-if="keysOpen"
        :ctrl-armed="Boolean(activePane?.ctrlArmed)"
        @key="sendKey"
        @ctrl="activePane?.armCtrl?.()"
        @keyboard="activePane?.openKeyboard?.()"
      />

      <ControlBar
        :desk="desk"
        :transcribing="server && (ending || (awakeHere && transcribing))"
        :shortcut="desk && visible ? fleet.shortcut : null"
        :dictates="dictates"
        :listening="listening"
        :recording="recording"
        :paired="paired"
        :sendable="sendable"
        :sending="sending"
        :unplaced="unplaced"
        :frozen="frozen"
        :answering="coarse && answering"
        :marked="marked"
        :keys-open="keysOpen"
        :noticed="Boolean(activePane?.noticed)"
        :awake="awakeHere"
        :speaking="awakeHere && speaking"
        :hushed="listeningPhase !== 'listening'"
        :holds="holds"
        @hush="hushVoice"
        @hold="holdMic"
        @sleep="free.end()"
        @abandon="cancelDictation"
        @dictate="dictateOnDemand"
        @stop="stopDictation"
        @send="submit(activeTab)"
        @keys="toggleKeys"
        @key="controls.press"
      />

      <FreeListeningDialog
        v-if="asking && visible"
        :host="spokenTo()"
        :desk="!coarse"
        :spoken="repliesSpoken(asking)"
        :watched="repliesWatched"
        @start="listenOn(asking)"
        @close="backToTerminal"
      />

      <TabList
        v-if="listed"
        :rows="listRows"
        :closable="!busy && !closing"
        :addable="!busy && !refusesNewTabs"
        @select="choose"
        @close="stopListed"
        @add="addFromList"
        @dismiss="closeList"
      />
    </div>
  </section>
</template>

<style lang="scss" scoped src="./SessionPane.scss"></style>
