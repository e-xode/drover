<script setup>
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey } from '../shared/errors'
import { actions, fleet } from '../stores/fleet'
import SettingLink from './SettingLink.vue'

const props = defineProps({
  machineId: { type: String, required: true },
  opened: { type: Boolean, default: false }
})
const emit = defineEmits(['open'])
const { t } = useI18n()

const listed = ref(null)
const busy = ref(false)
const error = ref('')
const after = ref('')

const REPLIER = 'claude'
const lacksReplies = (found) => found?.engine === 'ready' && found.replies === false
const olderThanReplies = computed(() => lacksReplies(listed.value))
const behind = computed(() => Boolean(listed.value?.behind) && !olderThanReplies.value)
const offered = computed(() =>
  (listed.value?.hooks || [])
    .filter((hook) => hook.standing !== 'unsupported' && !(olderThanReplies.value && hook.agent === REPLIER))
    .sort((one, other) => Number(other.agent === REPLIER) - Number(one.agent === REPLIER))
)
const outdatedNote = computed(() => {
  if (olderThanReplies.value) {
    return 'hooks.repliesOutdated'
  }
  return behind.value ? 'hooks.engineBehind' : ''
})
const refusal = computed(() => (listed.value?.refused ? t(`hooks.refused.${listed.value.refused}`) : ''))

async function ask(job) {
  busy.value = true
  error.value = ''
  try {
    listed.value = await job()
  } catch (err) {
    console.error(err)
    error.value = t(errorKey(err))
  }
  busy.value = false
}

function list() {
  return ask(() => actions.listHooks(props.machineId))
}

function set(hook, installed) {
  return ask(() => actions.setHook(props.machineId, hook.agent, installed))
}

async function update() {
  const tabsStay = behind.value && listed.value.replies
  await ask(() => actions.updateEngineForHooks(props.machineId))
  if (!error.value) {
    after.value = tabsStay ? 'hooks.afterBehind' : 'hooks.afterUpdate'
  }
}

async function offerUpdate() {
  try {
    const found = await actions.listHooks(props.machineId)
    if (!props.opened && (found.behind || lacksReplies(found))) {
      listed.value = found
    }
  } catch (err) {
    console.error(err)
  }
}

watch(
  () => props.opened,
  (opened) => opened && list()
)

onMounted(async () => {
  if (props.opened) {
    await list()
  } else if (fleet.speech.voice !== 'off') {
    await offerUpdate()
  }
})
</script>

<template>
  <SettingLink v-if="!opened" class="agent-hooks__open" :name="t('hooks.open')" opens="hooks" @open="emit('open')">
    <template v-if="outdatedNote" #about>{{ t(outdatedNote) }}</template>
  </SettingLink>
  <section v-else class="agent-hooks" :aria-label="t('hooks.open')">
    <p class="muted agent-hooks__intro">{{ t('hooks.intro') }}</p>
    <p v-if="!listed && busy" class="muted" role="status">{{ t('hooks.asking') }}</p>
    <p v-else-if="listed?.engine === 'absent'" class="muted">{{ t('hooks.engineAbsent') }}</p>
    <template v-else-if="listed?.engine === 'outdated'">
      <p class="muted">{{ t('hooks.engineOutdated') }}</p>
      <p v-if="fleet.windows[machineId]" class="muted">{{ t('machines.engineUpdateWindows') }}</p>
      <button class="button" type="button" :disabled="busy" @click="update">
        {{ busy ? t('machines.engineUpdating') : t('machines.engineUpdate') }}
      </button>
    </template>
    <ul v-else-if="listed" class="agent-hooks__list">
      <li v-if="olderThanReplies" class="agent-hooks__row">
        <div class="agent-hooks__what">
          <span class="agent-hooks__agent">{{ t('hooks.agents.claude') }}</span>
          <span class="muted agent-hooks__standing">{{ t('hooks.repliesOutdated') }}</span>
          <span v-if="fleet.windows[machineId]" class="muted agent-hooks__standing">{{ t('machines.engineUpdateWindows') }}</span>
        </div>
        <button class="button" type="button" :disabled="busy" @click="update">
          {{ busy ? t('machines.engineUpdating') : t('hooks.updateEngine') }}
        </button>
      </li>
      <li v-if="behind" class="agent-hooks__row">
        <div class="agent-hooks__what">
          <span class="muted agent-hooks__standing">{{ t('hooks.engineBehind') }}</span>
        </div>
        <button class="button" type="button" :disabled="busy" @click="update">
          {{ busy ? t('machines.engineUpdating') : t('hooks.updateEngine') }}
        </button>
      </li>
      <li v-for="hook in offered" :key="hook.agent" class="agent-hooks__row">
        <div class="agent-hooks__what">
          <span class="agent-hooks__agent">{{ t(hook.agent === REPLIER ? 'hooks.agents.claude' : `kinds.${hook.agent}`) }}</span>
          <span v-if="hook.agent === REPLIER" class="muted agent-hooks__standing">{{ t('hooks.claude') }}</span>
          <span class="muted agent-hooks__standing">{{ t(`hooks.standing.${hook.standing}`, { file: hook.file }) }}</span>
        </div>
        <button v-if="hook.standing === 'absent'" class="button" type="button" :disabled="busy" @click="set(hook, true)">
          {{ t('hooks.install') }}
        </button>
        <button v-else-if="hook.standing === 'installed'" class="button" type="button" :disabled="busy" @click="set(hook, false)">
          {{ t('common.remove') }}
        </button>
      </li>
      <li v-if="!offered.length && !olderThanReplies" class="muted">{{ t('hooks.noneHere') }}</li>
    </ul>
    <p v-if="after" class="agent-hooks__after" role="status">{{ t(after) }}</p>
    <p v-if="refusal" class="error-text" role="alert">{{ refusal }}</p>
    <p v-if="error" class="error-text" role="alert">{{ error }}</p>
  </section>
</template>

<style lang="scss" scoped src="./AgentHooks.scss"></style>
