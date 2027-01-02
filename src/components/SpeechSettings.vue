<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { backend } from '../backend'
import { resolveLocale } from '../i18n'
import { aloud } from '../shared/aloud'
import { spokenLanguage } from '../shared/dictationLanguage'
import { errorKey, normalizeError } from '../shared/errors'
import { sameServer } from '../shared/serverLines'
import { checkKey } from '../shared/interrupting'
import { checkFailureKey, checkSpeakers } from '../shared/speakerCheck'
import { spokenFailureKey, voiceOut } from '../shared/voiceOut'
import { actions, fleet } from '../stores/fleet'
import ChoiceGroup from './ChoiceGroup.vue'
import ServerLink from './ServerLink.vue'
import SettingGroup from './SettingGroup.vue'
import SettingLink from './SettingLink.vue'
import SettingRow from './SettingRow.vue'
import SwitchButton from './SwitchButton.vue'

const TEST_TEXTS = { '': 'settings.voice.test.idle', testing: 'settings.voice.test.running', ok: 'settings.voice.test.ok' }
const SERVER_FAILURES = ['voice_key_refused', 'voice_paused', 'voice_unreachable']
const BLOCKED = ['testing', 'voice_key_refused', 'voice_paused']
const STEPS = ['transcription', 'enter', 'turn', 'noticed', 'fetch', 'tries', 'sound', 'wait', 'pieces']
const COUNTS = ['tries', 'pieces']

const props = defineProps({
  page: { type: String, default: '' }
})
const emit = defineEmits(['open'])
const { t, locale } = useI18n()
const address = ref('')
const model = ref('')
const name = ref('')
const key = ref('')
const test = ref('')
const error = ref('')
const checking = ref(false)
let checked = null
let queue = Promise.resolve()
let asked = 0
let sample = null

const chosen = computed(() => fleet.speech.voice)
const server = computed(() => chosen.value === 'server')
const phone = computed(() => fleet.voice.choices.includes('device'))
const choices = computed(() => fleet.speech.choices.filter((item) => item !== 'device' || fleet.speechDevice || chosen.value === item))
const hints = computed(() => ['replies.hint', ...(chosen.value === 'device' && phone.value ? ['replies.hintPhone'] : [])])
const moving = ref(false)
const unsaved = computed(() => address.value.trim() !== fleet.speech.address)
const testState = computed(() => (fleet.speech.refused && test.value !== 'voice_paused' && test.value !== 'testing' ? 'voice_key_refused' : test.value))
const testText = computed(() => TEST_TEXTS[testState.value] || `settings.voice.test.${testState.value}`)
const testFailed = computed(() => !(testState.value in TEST_TEXTS))
const testable = computed(() => Boolean(fleet.speech.address) && fleet.speech.hasKey && !BLOCKED.includes(testState.value))
const interruptible = computed(() => chosen.value !== 'off' && fleet.voice.transcriber !== 'off' && fleet.output.kind !== 'unknown')
const checkable = computed(() => interruptible.value && fleet.interrupting.on && fleet.output.kind === 'speakers')
const checkResult = computed(() => (checking.value ? '' : (fleet.interrupting.checks[checkKey(chosen.value, fleet.output)] ?? '')))
const checkText = computed(() => ({ passed: 'replies.checkPassed', failed: 'replies.checkFailed' })[checkResult.value] ?? 'replies.checkHint')
const lastReading = computed(() => (!fleet.interrupting.on || (checkable.value && !fleet.output.cancels && fleet.lastReading?.why === 'unchecked') ? null : fleet.lastReading))
const speakable = computed(() => chosen.value !== 'server' || testable.value)
const seconds = computed(() => new Intl.NumberFormat(locale.value, { style: 'unit', unit: 'second', minimumFractionDigits: 1, maximumFractionDigits: 1 }))
const times = computed(() =>
  STEPS.filter((step) => fleet.lastTimes?.[step] !== undefined).map((step) => {
    const measured = fleet.lastTimes[step]
    return { step, shown: COUNTS.includes(step) ? measured : seconds.value.format(measured / 1000) }
  })
)

function label(item) {
  if (item === 'device') {
    return t(phone.value ? 'replies.choices.phone' : 'replies.choices.computer')
  }
  return t(`replies.choices.${item}`)
}

const options = computed(() => choices.value.map((value) => ({ value, label: label(value) })))

function run(job) {
  queue = queue.then(async () => {
    error.value = ''
    try {
      await job()
    } catch (err) {
      console.error(err)
      error.value = t(errorKey(err))
    }
  })
  return queue
}

function silence() {
  asked += 1
  checking.value = false
  checked?.cancel()
  checked = null
  if (test.value === 'testing') {
    test.value = ''
    voiceOut.cancel().catch((err) => console.error(err))
  }
  sample?.stop().catch((err) => console.error(err))
  sample = null
}

function choose(item) {
  if (item !== chosen.value) {
    silence()
    run(() => actions.chooseSpeech(item))
  }
}

function applyServer(typed) {
  silence()
  test.value = ''
  run(async () => {
    await actions.setSpeechAddress(typed)
    if (address.value.trim() === typed.address) {
      address.value = fleet.speech.address
    }
  })
}

function typedServer() {
  return { address: address.value.trim(), model: model.value.trim(), name: name.value.trim() }
}

function saveServer() {
  const typed = typedServer()
  moving.value = Boolean(typed.address) && fleet.speech.hasKey && !sameServer(typed.address, fleet.speech.address)
  if (!typed.address) {
    address.value = fleet.speech.address
    return
  }
  const unchanged = typed.address === fleet.speech.address && typed.model === fleet.speech.model && typed.name === fleet.speech.name
  if (!moving.value && !unchanged) {
    applyServer(typed)
  }
}

function changeServer() {
  moving.value = false
  applyServer(typedServer())
}

function keepServer() {
  moving.value = false
  address.value = fleet.speech.address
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
  run(() => actions.setSpeechKey(typed, at))
}

function removeKey() {
  silence()
  test.value = ''
  run(() => actions.setSpeechKey(null, fleet.speech.address))
}

function interrupt(on) {
  if (!on) {
    silence()
  }
  actions.setInterrupting(on)
}

function failed(err) {
  const { code } = normalizeError(err)
  if (server.value && SERVER_FAILURES.includes(code)) {
    test.value = code
  } else {
    test.value = ''
    error.value = t(spokenFailureKey(err, chosen.value))
  }
}

function checkFailed(err) {
  const key = checkFailureKey(err)
  if (key) {
    test.value = ''
    error.value = t(key)
  } else {
    failed(err)
  }
}

const spokenLocale = () => resolveLocale(spokenLanguage(fleet.dictationLanguage, fleet.settings.language))

function sampleOf(key) {
  const locale = spokenLocale()
  return voiceOut.utterance(chosen.value, t(key, {}, { locale }), locale)
}

async function readOutput() {
  try {
    await actions.readOutput()
  } catch (err) {
    console.error(err)
  }
}

async function runCheck(mine) {
  const voice = chosen.value
  const output = await actions.readOutput()
  if (mine !== asked || output.kind !== 'speakers') {
    return
  }
  const next = await sampleOf('replies.checkText')
  if (mine !== asked) {
    return
  }
  const language = spokenLanguage(fleet.dictationLanguage, fleet.settings.language)
  const key = checkKey(voice, output)
  checked = checkSpeakers({
    listen: (events, options) => backend.listenFreely(language, events, options),
    halt: (over) => backend.listenFreelyStop(over),
    sample: { play: () => next.play(undefined, true), stop: next.stop },
    unchanged: async () => checkKey(voice, await actions.readOutput()) === key
  })
  const release = aloud.hold()
  try {
    const result = await checked.run()
    if (result) {
      actions.keepCheck(key, result)
    }
  } finally {
    release()
  }
}

async function check() {
  voiceOut.wake()
  silence()
  const mine = asked
  checking.value = true
  await queue
  error.value = ''
  try {
    if (mine === asked) {
      await runCheck(mine)
    }
  } catch (err) {
    console.error(err)
    if (mine === asked) {
      checkFailed(err)
    }
  }
  if (mine === asked) {
    checking.value = false
  }
}

async function listen() {
  voiceOut.wake()
  silence()
  const mine = asked
  await queue
  if (mine !== asked) {
    return
  }
  error.value = ''
  test.value = server.value ? 'testing' : ''
  let release = () => {}
  let next = null
  try {
    if (server.value) {
      await actions.testSpeech()
      if (mine !== asked) {
        return
      }
      test.value = 'ok'
    }
    next = await sampleOf('replies.sample')
    if (mine !== asked) {
      return
    }
    sample = next
    release = aloud.hold()
    await next.play()
  } catch (err) {
    console.error(err)
    if (mine === asked) {
      failed(err)
    }
  } finally {
    release()
    if (sample === next) {
      sample = null
    }
  }
}

watch(
  () => [fleet.speech.address, fleet.speech.model, fleet.speech.name],
  (values) => {
    address.value = values[0]
    model.value = values[1]
    name.value = values[2]
  },
  { immediate: true }
)

watch(() => props.page, silence)
watch(
  () => props.page === 'times' && !times.value.length,
  (gone) => {
    if (gone) {
      emit('open', '')
    }
  },
  { immediate: true }
)

onMounted(() => {
  readOutput()
  run(async () => {
    await actions.readSpeech()
    await actions.readSpeechDevice()
  })
})
onBeforeUnmount(silence)
</script>

<template>
  <div class="voice">
    <template v-if="page === 'server'">
      <div class="voice__row">
        <label class="voice__label" for="speech-address">{{ t('settings.voice.address') }}</label>
        <input id="speech-address" v-model="address" class="field__input voice__input" type="text" inputmode="url" autocomplete="off" autocapitalize="off" spellcheck="false" placeholder="https://" maxlength="500" @change="saveServer" />
        <p class="voice__hint voice__hint--under voice__hint--field">{{ t('replies.hintServer') }}</p>
      </div>
      <div v-if="moving" class="voice__row voice__row--move" role="alert">
        <span class="voice__message">{{ t('settings.voice.moveKey') }}</span>
        <button class="button" type="button" @click="keepServer">{{ t('common.cancel') }}</button>
        <button class="button" type="button" data-move @click="changeServer">{{ t('settings.voice.move') }}</button>
      </div>
      <div class="voice__row">
        <label class="voice__label" for="speech-key">{{ t('settings.voice.key') }}</label>
        <span class="voice__pair">
          <input id="speech-key" v-model="key" class="field__input voice__input" type="password" autocomplete="new-password" maxlength="512" :readonly="unsaved" :placeholder="fleet.speech.hasKey ? t('settings.voice.keySaved') : ''" @change="saveKey" />
          <button v-if="fleet.speech.hasKey" class="button voice__remove" type="button" @click="removeKey">{{ t('common.remove') }}</button>
        </span>
      </div>
      <div class="voice__row">
        <label class="voice__label" for="speech-model">{{ t('replies.model') }}</label>
        <input id="speech-model" v-model="model" class="field__input voice__input" type="text" autocomplete="off" autocapitalize="off" spellcheck="false" placeholder="tts-1" maxlength="64" @change="saveServer" />
      </div>
      <div class="voice__row">
        <label class="voice__label" for="speech-voice">{{ t('replies.voice') }}</label>
        <input id="speech-voice" v-model="name" class="field__input voice__input" type="text" autocomplete="off" autocapitalize="off" spellcheck="false" placeholder="alloy" maxlength="64" @change="saveServer" />
      </div>
      <div class="voice__row">
        <span class="voice__message" :class="{ 'voice__message--failed': testFailed, 'voice__message--quiet': testState === '' || testState === 'testing' }" role="status">{{ t(testText) }}</span>
        <button class="button" type="button" :disabled="!testable" @click="listen">{{ t('replies.listen') }}</button>
      </div>
      <p v-if="error" class="error-text" role="alert">{{ error }}</p>
    </template>
    <dl v-else-if="page === 'times'" class="speech__times">
      <template v-for="time in times" :key="time.step">
        <dt>{{ t(`replies.times.${time.step}`) }}</dt>
        <dd class="speech__time">{{ time.shown }}</dd>
      </template>
    </dl>
    <template v-else>
      <SettingGroup>
        <SettingRow :name="t('replies.who')" stacked>
          <ChoiceGroup :label="t('replies.who')" :options="options" :chosen="chosen" @choose="choose" />
          <template #about>{{ hints.map((item) => t(item)).join(' ') }}</template>
        </SettingRow>
        <ServerLink v-if="server" :name="t('replies.server')" opens="replyServer" :address="fleet.speech.address" :has-key="fleet.speech.hasKey" :test-state="testState" sent="replies.hintServer" @open="emit('open', 'replyServer')" />
        <SettingRow v-else-if="chosen === 'device'" :name="t('replies.try')" beside>
          <button class="button" type="button" @click="listen">{{ t('replies.listen') }}</button>
        </SettingRow>
      </SettingGroup>
      <p v-if="chosen !== 'off' && fleet.voice.transcriber === 'off'" class="speech__note">{{ t('replies.noDictation') }}</p>
      <SettingGroup v-if="interruptible || times.length">
        <template v-if="interruptible">
          <SettingRow :name="t('replies.interrupt')" beside>
            <template #about>
              {{ t('replies.interruptHint') }}
              <span v-if="lastReading" class="speech__why">{{ t(`replies.why.${lastReading.why}`, { ms: lastReading.ms }) }}</span>
            </template>
            <SwitchButton :on="fleet.interrupting.on" :label="t('replies.interrupt')" @toggle="interrupt(!fleet.interrupting.on)" />
          </SettingRow>
          <SettingRow v-if="checkable && !fleet.output.cancels" :name="t('replies.noCancel')" muted />
          <SettingRow v-else-if="checkable" :name="t('replies.check')" beside>
            <template #about>
              <span class="speech__checked" :class="`speech__checked--${checkResult || 'unknown'}`" role="status">{{ t(checkText) }}</span>
            </template>
            <button class="button" type="button" :aria-label="t('replies.check')" :disabled="checking || !speakable" @click="check">{{ t('replies.checkRun') }}</button>
          </SettingRow>
        </template>
        <SettingLink v-if="times.length" :name="t('replies.times.title')" opens="times" @open="emit('open', 'times')" />
      </SettingGroup>
      <p v-if="error" class="error-text" role="alert">{{ error }}</p>
    </template>
  </div>
</template>

<style lang="scss" scoped src="./SpeechSettings.scss"></style>
