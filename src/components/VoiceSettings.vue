<script setup>
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { FREE_SILENCES, LENGTHS, SILENCES, secondsShown } from '../shared/dictationLimits'
import { errorKey, normalizeError } from '../shared/errors'
import { sameServer } from '../shared/serverLines'
import { transcripts } from '../shared/transcripts'
import { dictatesWith, onServer } from '../shared/voice'
import { actions, fleet } from '../stores/fleet'
import ChoiceGroup from './ChoiceGroup.vue'
import ServerLink from './ServerLink.vue'
import SettingGroup from './SettingGroup.vue'
import SettingLink from './SettingLink.vue'
import SettingRow from './SettingRow.vue'

const LANGUAGES = ['auto', 'en', 'fr']
const TEST_TEXTS = { '': 'settings.voice.test.idle', testing: 'settings.voice.test.running', ok: 'settings.voice.test.ok' }
const BLOCKED = ['testing', 'voice_key_refused', 'voice_paused']

const props = defineProps({
  page: { type: String, default: '' }
})
const emit = defineEmits(['open'])
const { t, locale } = useI18n()
const address = ref('')
const model = ref('')
const key = ref('')
const test = ref('')
const error = ref('')
let queue = Promise.resolve()
transcripts.purge()

const dictates = computed(() => dictatesWith(fleet.voice))
const server = computed(() => onServer(fleet.voice))
const moving = ref(false)
const unsaved = computed(() => address.value.trim() !== fleet.voice.address)
const phone = computed(() => fleet.voice.choices.includes('device'))
const testState = computed(() => (fleet.voice.refused && test.value !== 'voice_paused' && test.value !== 'testing' ? 'voice_key_refused' : test.value))
const testText = computed(() => TEST_TEXTS[testState.value] || `settings.voice.test.${testState.value}`)
const testFailed = computed(() => !(testState.value in TEST_TEXTS))
const testable = computed(() => Boolean(fleet.voice.address) && fleet.voice.hasKey && !BLOCKED.includes(testState.value))
const sizeable = computed(() => server.value && fleet.dictationLimits.longest === LENGTHS.at(-1))
const transcriptsListed = computed(() => dictates.value || transcripts.entries.value.length > 0)
const whoHint = computed(() => {
  if (!dictates.value) {
    return phone.value ? 'settings.voice.hint.offPhone' : 'settings.voice.hint.offDesktop'
  }
  return server.value ? '' : 'settings.voice.hint.device'
})
const whoOptions = computed(() => fleet.voice.choices.map((value) => ({ value, label: t(`settings.voice.choices.${value}`) })))
const languageOptions = computed(() => LANGUAGES.map((value) => ({ value, label: t(`settings.languages.${value}`) })))
const silenceOptions = computed(() => SILENCES.map((value) => ({ value, label: t('settings.voice.seconds', { count: value }) })))
const freeOptions = computed(() => FREE_SILENCES.map((value) => ({ value, label: t('settings.voice.seconds', { count: secondsShown(value, locale.value) }) })))
const lengthOptions = computed(() => LENGTHS.map((value) => ({ value, label: t('settings.voice.minutes', { count: value / 60 }) })))

function report(err) {
  error.value = t(errorKey(err))
}

function run(job, failed = report) {
  queue = queue.then(async () => {
    error.value = ''
    try {
      await job()
    } catch (err) {
      console.error(err)
      failed(err)
    }
  })
  return queue
}

function choose(transcriber) {
  if (transcriber !== fleet.voice.transcriber) {
    run(() => actions.chooseTranscriber(transcriber))
  }
}

function applyServer(typed) {
  test.value = ''
  run(async () => {
    await actions.setVoiceAddress(typed)
    if (address.value.trim() === typed.address) {
      address.value = fleet.voice.address
    }
  })
}

function typedServer() {
  return { address: address.value.trim(), model: model.value.trim() }
}

function saveServer() {
  const typed = typedServer()
  moving.value = Boolean(typed.address) && fleet.voice.hasKey && !sameServer(typed.address, fleet.voice.address)
  if (!typed.address) {
    address.value = fleet.voice.address
  } else if (!moving.value && (typed.address !== fleet.voice.address || typed.model !== fleet.voice.model)) {
    applyServer(typed)
  }
}

function changeServer() {
  moving.value = false
  applyServer(typedServer())
}

function keepServer() {
  moving.value = false
  address.value = fleet.voice.address
  saveServer()
}

watch(
  () => props.page,
  () => moving.value && keepServer()
)

function saveKey() {
  const typed = key.value
  if (!typed || unsaved.value) {
    return
  }
  const at = address.value.trim()
  key.value = ''
  test.value = ''
  run(() => actions.setVoiceKey(typed, at))
}

function removeKey() {
  test.value = ''
  run(() => actions.setVoiceKey(null))
}

function runTest() {
  run(
    async () => {
      test.value = 'testing'
      await actions.testVoice()
      test.value = 'ok'
    },
    (err) => {
      const { code } = normalizeError(err)
      if (['voice_key_refused', 'voice_paused', 'voice_unreachable'].includes(code)) {
        test.value = code
      } else {
        test.value = ''
        report(err)
      }
    }
  )
}

watch(
  () => fleet.voice.address,
  (value) => (address.value = value),
  { immediate: true }
)

watch(
  () => fleet.voice.model,
  (value) => (model.value = value),
  { immediate: true }
)

onMounted(() => run(() => actions.readVoice()))
</script>

<template>
  <div class="voice">
    <template v-if="page === 'server'">
      <div class="voice__row">
        <label class="voice__label" for="voice-address">{{ t('settings.voice.address') }}</label>
        <input id="voice-address" v-model="address" class="field__input voice__input" type="text" inputmode="url" autocomplete="off" autocapitalize="off" spellcheck="false" placeholder="https://" maxlength="500" @change="saveServer" />
        <p class="voice__hint voice__hint--under voice__hint--field">{{ t('settings.voice.hint.server') }}</p>
      </div>
      <div v-if="moving" class="voice__row voice__row--move" role="alert">
        <span class="voice__message">{{ t('settings.voice.moveKey') }}</span>
        <button class="button" type="button" @click="keepServer">{{ t('common.cancel') }}</button>
        <button class="button" type="button" data-move @click="changeServer">{{ t('settings.voice.move') }}</button>
      </div>
      <div class="voice__row">
        <label class="voice__label" for="voice-key">{{ t('settings.voice.key') }}</label>
        <span class="voice__pair">
          <input id="voice-key" v-model="key" class="field__input voice__input" type="password" autocomplete="new-password" maxlength="512" :readonly="unsaved" :placeholder="fleet.voice.hasKey ? t('settings.voice.keySaved') : ''" @change="saveKey" />
          <button v-if="fleet.voice.hasKey" class="button voice__remove" type="button" @click="removeKey">{{ t('common.remove') }}</button>
        </span>
      </div>
      <div class="voice__row">
        <label class="voice__label" for="voice-model">{{ t('replies.model') }}</label>
        <input id="voice-model" v-model="model" class="field__input voice__input" type="text" autocomplete="off" autocapitalize="off" spellcheck="false" maxlength="64" :placeholder="t('settings.voice.optional')" @change="saveServer" />
      </div>
      <div class="voice__row">
        <span class="voice__message" :class="{ 'voice__message--failed': testFailed, 'voice__message--quiet': testState === '' || testState === 'testing' }" role="status">{{ t(testText) }}</span>
        <button class="button" type="button" :disabled="!testable" @click="runTest">{{ t('settings.voice.test.run') }}</button>
      </div>
      <p v-if="error" class="error-text" role="alert">{{ error }}</p>
    </template>
    <template v-else>
      <SettingGroup>
        <SettingRow :name="t('settings.voice.who')" stacked>
          <ChoiceGroup :label="t('settings.voice.who')" :options="whoOptions" :chosen="fleet.voice.transcriber" @choose="choose" />
          <template v-if="whoHint" #about>{{ t(whoHint) }}</template>
        </SettingRow>
        <ServerLink v-if="server" :name="t('settings.voice.server')" opens="dictationServer" :address="fleet.voice.address" :has-key="fleet.voice.hasKey" :test-state="testState" sent="settings.voice.hint.server" @open="emit('open', 'dictationServer')" />
        <template v-if="dictates">
          <SettingRow :name="t('settings.voice.language')">
            <ChoiceGroup :label="t('settings.voice.language')" :options="languageOptions" :chosen="fleet.dictationLanguage" @choose="actions.setDictationLanguage" />
          </SettingRow>
          <SettingRow :name="t('settings.voice.silence')">
            <ChoiceGroup :label="t('settings.voice.silence')" :options="silenceOptions" :chosen="fleet.dictationLimits.silence" @choose="(silence) => actions.setDictationLimits({ silence })" />
            <template v-if="!server" #about>{{ t('settings.voice.hint.silencePhone') }}</template>
          </SettingRow>
          <SettingRow :name="t('settings.voice.longest')">
            <ChoiceGroup :label="t('settings.voice.longest')" :options="lengthOptions" :chosen="fleet.dictationLimits.longest" @choose="(longest) => actions.setDictationLimits({ longest })" />
            <template v-if="sizeable" #about>{{ t('settings.voice.hint.longestServer') }}</template>
          </SettingRow>
        </template>
        <SettingLink v-if="transcriptsListed" :name="t('transcripts.title')" :value="t('transcripts.kept')" opens="transcripts" @open="emit('open', 'transcripts')" />
      </SettingGroup>
      <SettingGroup v-if="dictates" :title="t('settings.voice.free')">
        <SettingRow :name="t('settings.voice.freeSilence')">
          <ChoiceGroup :label="`${t('settings.voice.free')}: ${t('settings.voice.freeSilence')}`" :options="freeOptions" :chosen="fleet.dictationLimits.free" @choose="(free) => actions.setDictationLimits({ free })" />
          <template #about>{{ t('settings.voice.hint.listening') }}</template>
        </SettingRow>
      </SettingGroup>
      <p v-if="error" class="error-text" role="alert">{{ error }}</p>
      <p v-if="dictates && phone" class="voice__hint">{{ t('settings.voice.hint.keyboard') }}</p>
    </template>
  </div>
</template>

<style lang="scss" scoped src="./VoiceSettings.scss"></style>
