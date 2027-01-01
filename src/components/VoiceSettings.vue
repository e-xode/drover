<script setup>
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { FREE_SILENCES, LENGTHS, SILENCES, secondsShown } from '../shared/dictationLimits'
import { errorKey, normalizeError } from '../shared/errors'
import { transcripts } from '../shared/transcripts'
import { dictatesWith, onServer } from '../shared/voice'
import { actions, fleet } from '../stores/fleet'
import AppIcon from './AppIcon.vue'

const LANGUAGES = ['auto', 'en', 'fr']
const TEST_TEXTS = { '': 'settings.voice.test.idle', testing: 'settings.voice.test.running', ok: 'settings.voice.test.ok' }
const BLOCKED = ['testing', 'voice_key_refused', 'voice_paused']

const emit = defineEmits(['transcripts'])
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
const unsaved = computed(() => address.value.trim() !== fleet.voice.address)
const phone = computed(() => fleet.voice.choices.includes('device'))
const testState = computed(() => (fleet.voice.refused && test.value !== 'voice_paused' && test.value !== 'testing' ? 'voice_key_refused' : test.value))
const testText = computed(() => TEST_TEXTS[testState.value] || `settings.voice.test.${testState.value}`)
const testFailed = computed(() => !(testState.value in TEST_TEXTS))
const testable = computed(() => Boolean(fleet.voice.address) && fleet.voice.hasKey && !BLOCKED.includes(testState.value))
const serviceHint = computed(() => {
  const sent = server.value ? 'settings.voice.hint.server' : 'settings.voice.hint.device'
  return [sent, 'settings.voice.hint.listening']
})
const silenceHints = computed(() => (server.value ? [] : ['settings.voice.hint.silencePhone']))
const longestHints = computed(() => {
  const sizeable = server.value && fleet.dictationLimits.longest === LENGTHS.at(-1)
  return [...(sizeable ? ['settings.voice.hint.longestServer'] : []), 'settings.voice.hint.ownPauses']
})
const transcriptsListed = computed(() => dictates.value || transcripts.entries.value.length > 0)
const closingHint = computed(() => {
  if (!dictates.value) {
    return phone.value ? 'settings.voice.hint.offPhone' : 'settings.voice.hint.offDesktop'
  }
  return phone.value ? 'settings.voice.hint.keyboard' : ''
})

function say(keys) {
  return keys.map((name) => t(name)).join(' ')
}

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

function saveServer() {
  const typed = { address: address.value.trim(), model: model.value.trim() }
  if (!typed.address) {
    address.value = fleet.voice.address
  } else if (typed.address !== fleet.voice.address || typed.model !== fleet.voice.model) {
    test.value = ''
    run(async () => {
      await actions.setVoiceAddress(typed)
      if (address.value.trim() === typed.address) {
        address.value = fleet.voice.address
      }
    })
  }
}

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
    <div class="voice__row">
      <span class="voice__label">{{ t(phone ? 'settings.voice.who' : 'settings.voice.transcription') }}</span>
      <span class="choices" role="group" :aria-label="t(phone ? 'settings.voice.who' : 'settings.voice.transcription')">
        <button v-for="name in fleet.voice.choices" :key="name" class="choice" type="button" :aria-pressed="name === fleet.voice.transcriber" @click="choose(name)">
          {{ t(`settings.voice.choices.${name}`) }}
        </button>
      </span>
      <p v-if="dictates && !server" class="voice__hint voice__hint--under">{{ say(serviceHint) }}</p>
    </div>
    <template v-if="server">
      <div class="voice__row">
        <label class="voice__label" for="voice-address">{{ t('settings.voice.address') }}</label>
        <input id="voice-address" v-model="address" class="field__input voice__input" type="text" inputmode="url" autocomplete="off" autocapitalize="off" spellcheck="false" placeholder="https://" maxlength="500" @change="saveServer" />
        <p class="voice__hint voice__hint--under voice__hint--field">{{ say(serviceHint) }}</p>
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
    </template>
    <template v-if="dictates">
      <div class="voice__row">
        <span class="voice__label">{{ t('settings.voice.language') }}</span>
        <span class="choices" role="group" :aria-label="t('settings.voice.language')">
          <button v-for="language in LANGUAGES" :key="language" class="choice" type="button" :aria-pressed="language === fleet.dictationLanguage" @click="actions.setDictationLanguage(language)">
            {{ t(`settings.languages.${language}`) }}
          </button>
        </span>
      </div>
      <div class="voice__row">
        <span class="voice__label voice__label--long">{{ t('settings.voice.silence') }}</span>
        <span class="choices" role="group" :aria-label="t('settings.voice.silence')">
          <button v-for="seconds in SILENCES" :key="seconds" class="choice" type="button" :aria-pressed="seconds === fleet.dictationLimits.silence" @click="actions.setDictationLimits({ silence: seconds })">
            {{ t('settings.voice.seconds', { count: seconds }) }}
          </button>
        </span>
        <p v-if="silenceHints.length" class="voice__hint voice__hint--under">{{ say(silenceHints) }}</p>
      </div>
      <div class="voice__row">
        <span class="voice__label voice__label--long">{{ t('settings.voice.freeSilence') }}</span>
        <span class="choices" role="group" :aria-label="t('settings.voice.freeSilence')">
          <button v-for="free in FREE_SILENCES" :key="free" class="choice" type="button" :aria-pressed="free === fleet.dictationLimits.free" @click="actions.setDictationLimits({ free })">
            {{ t('settings.voice.seconds', { count: secondsShown(free, locale) }) }}
          </button>
        </span>
        <p v-if="silenceHints.length" class="voice__hint voice__hint--under">{{ say(silenceHints) }}</p>
      </div>
      <div class="voice__row">
        <span class="voice__label voice__label--long">{{ t('settings.voice.longest') }}</span>
        <span class="choices" role="group" :aria-label="t('settings.voice.longest')">
          <button v-for="seconds in LENGTHS" :key="seconds" class="choice" type="button" :aria-pressed="seconds === fleet.dictationLimits.longest" @click="actions.setDictationLimits({ longest: seconds })">
            {{ t('settings.voice.minutes', { count: seconds / 60 }) }}
          </button>
        </span>
        <p class="voice__hint voice__hint--under">{{ say(longestHints) }}</p>
      </div>
    </template>
    <div v-if="transcriptsListed" class="voice__row">
      <button class="voice__open" type="button" @click="emit('transcripts')">
        <span class="voice__open-name">{{ t('transcripts.title') }}</span>
        <span class="voice__open-value">{{ t('transcripts.kept') }}</span>
        <AppIcon class="voice__open-mark" name="chevron" />
      </button>
    </div>
    <p v-if="error" class="error-text" role="alert">{{ error }}</p>
    <p v-if="closingHint" class="voice__hint">{{ t(closingHint) }}</p>
  </div>
</template>

<style lang="scss" scoped src="./VoiceSettings.scss"></style>
