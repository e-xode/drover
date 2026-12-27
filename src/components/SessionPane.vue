<script setup>
import { computed, nextTick, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { paneFor } from '../panes'
import { errorKey } from '../shared/errors'
import { TAB_KINDS, tabLabel } from '../shared/names'
import { actions } from '../stores/fleet'
import FocusIcon from './FocusIcon.vue'
import KeyBar from './KeyBar.vue'

const props = defineProps({
  machine: { type: Object, required: true },
  session: { type: Object, required: true },
  activeTab: { type: String, default: '' },
  focused: { type: Boolean, default: false }
})
const emit = defineEmits(['open-menu', 'focus-mode'])
const { t } = useI18n()
const panes = ref({})
const stopping = ref(null)
const busy = ref(false)
const error = ref('')

const activePane = computed(() => panes.value[props.activeTab] || null)

watch(
  () => props.focused,
  async () => {
    await nextTick()
    activePane.value?.focus?.()
  }
)

function label(tab) {
  return tabLabel(tab, t(`kinds.${tab.kind}`))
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
    error.value = t(errorKey(err))
  }
  busy.value = false
}

function add(kind) {
  return run(() => actions.addTab(props.machine.id, props.session.name, kind, ''))
}

function stop(tab) {
  stopping.value = null
  return run(() => actions.killTab(props.machine.id, tab.tmuxName))
}
</script>

<template>
  <section class="session-pane">
    <header v-show="!focused" class="session-pane__bar">
      <button class="button button--ghost session-pane__menu" type="button" :aria-label="t('sessions.menu')" @click="emit('open-menu')">☰</button>
      <div class="session-pane__tabs" role="tablist">
        <div v-for="tab in session.tabs" :key="tab.tmuxName" class="tab" :class="{ 'tab--active': tab.tmuxName === activeTab }">
          <button
            class="tab__select"
            type="button"
            role="tab"
            :aria-selected="tab.tmuxName === activeTab"
            @click="actions.selectTab(machine.id, session.name, tab.tmuxName)"
          >
            {{ label(tab) }}
          </button>
          <button class="tab__close" type="button" :title="t('sessions.closeTab')" :aria-label="t('sessions.closeTab')" @click="stopping = tab">✕</button>
        </div>
      </div>
      <div class="session-pane__add" :aria-label="t('sessions.addTab')">
        <button v-for="kind in TAB_KINDS" :key="kind" class="button button--ghost" type="button" :disabled="busy" @click="add(kind)">
          + {{ t(`kinds.${kind}`) }}
        </button>
        <button class="button button--ghost" type="button" :title="t('focus.enter')" :aria-label="t('focus.enter')" @click="emit('focus-mode')">
          <FocusIcon />
        </button>
      </div>
    </header>

    <div v-if="stopping" class="session-pane__notice" role="alertdialog">
      <span>{{ t('sessions.closeTabConfirm', { name: label(stopping) }) }}</span>
      <button class="button" type="button" @click="stopping = null">{{ t('common.cancel') }}</button>
      <button class="button button--danger" type="button" @click="stop(stopping)">{{ t('sessions.stop') }}</button>
    </div>
    <p v-if="error" class="session-pane__notice error-text" role="alert">{{ error }}</p>

    <div class="session-pane__body">
      <div v-for="tab in session.tabs" v-show="tab.tmuxName === activeTab" :key="tab.tmuxName" class="session-pane__view" role="tabpanel">
        <component
          :is="paneFor(tab)"
          :ref="(instance) => setPane(tab.tmuxName, instance)"
          :machine-id="machine.id"
          :tab="tab"
          :active="tab.tmuxName === activeTab"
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
