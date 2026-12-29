<script setup>
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey, normalizeError } from '../shared/errors'
import { isKeychainSilent, keyStanding } from '../shared/keys'
import { actions, fleet } from '../stores/fleet'
import KeyImport from './KeyImport.vue'

const MIN_PASSPHRASE = 8

const props = defineProps({
  gate: { type: Boolean, default: false }
})
const emit = defineEmits(['cancel'])
const mode = defineModel('mode', { type: String, default: 'form' })
const { t } = useI18n()
const passphrase = ref('')
const repeat = ref('')
const busy = ref(false)
const error = ref('')

const state = computed(() => fleet.key.state)
const silent = computed(() => isKeychainSilent(fleet.keyError))
const absent = computed(() => keyStanding(fleet.key, fleet.keyError) === 'none')
const leftover = computed(() => state.value === 'unreadable')
const offering = computed(() => props.gate && absent.value && mode.value === 'form')
const creating = computed(() => absent.value && !offering.value)
const unlocking = computed(() => state.value === 'locked')
const ownKeys = computed(() => fleet.key.canImport)
const inKeychain = computed(() => fleet.key.storage === 'keyring')
const asksPassphrase = computed(() => fleet.key.needsPassphrase && (creating.value || unlocking.value))
const mismatch = computed(() => creating.value && repeat.value !== '' && repeat.value !== passphrase.value)
const blocked = computed(
  () => busy.value || (asksPassphrase.value && (passphrase.value.length < MIN_PASSPHRASE || (creating.value && repeat.value !== passphrase.value)))
)
const offersImport = computed(() => fleet.key.canImport && (!props.gate || (creating.value && leftover.value)))
const continueLabel = computed(() => {
  if (ownKeys.value) {
    return 'key.continueOwn'
  }
  return leftover.value ? 'key.continueNone' : 'key.later'
})

function show(next) {
  error.value = ''
  passphrase.value = ''
  repeat.value = ''
  mode.value = next
}

async function readAgain() {
  try {
    await (fleet.startupError ? actions.start() : actions.refreshKey())
  } catch (err) {
    console.error(err)
  }
}

async function retry() {
  busy.value = true
  await readAgain()
  busy.value = false
}

async function refused(err) {
  const before = state.value
  error.value = t(errorKey(err))
  if (normalizeError(err).code !== 'key_exists') {
    return
  }
  await readAgain()
  if (state.value !== before) {
    show('form')
  }
}

async function attempt(change) {
  busy.value = true
  error.value = ''
  try {
    await change()
    show('form')
  } catch (err) {
    console.error(err)
    await refused(err)
  }
  busy.value = false
}

function create() {
  return attempt(() => actions.createKey(fleet.key.needsPassphrase ? passphrase.value : null, leftover.value))
}

function begin() {
  if (leftover.value || fleet.key.needsPassphrase) {
    show('create')
    return null
  }
  return create()
}

function submit() {
  if (offering.value) {
    return null
  }
  return creating.value ? create() : attempt(() => actions.unlockKey(passphrase.value))
}

function leave() {
  if (props.gate) {
    show('form')
  } else {
    emit('cancel')
  }
}

function skip() {
  return actions.skipKey()
}
</script>

<template>
  <div v-if="fleet.keyError" class="key-setup" :class="{ 'key-setup--gate': gate }">
    <p v-if="silent" class="key-setup__intro">{{ t('key.keychainIntro') }}</p>
    <template v-else>
      <p class="error-text" role="alert">{{ t(errorKey(fleet.keyError)) }}</p>
      <p class="muted">{{ t('key.storeUnavailable') }}</p>
    </template>
    <div class="key-setup__actions">
      <button class="button button--primary" type="button" :disabled="busy" @click="retry">{{ t('common.retry') }}</button>
      <button v-if="gate" class="button" type="button" :disabled="busy" @click="skip">{{ t('key.continueWithout') }}</button>
    </div>
    <p v-if="gate && silent" class="muted key-setup__hint">{{ t('key.keychainHint') }}</p>
  </div>
  <KeyImport v-else-if="mode === 'import'" :replacing="state !== 'missing'" @done="show('form')" @cancel="show(gate ? 'create' : 'form')" />
  <div v-else-if="offering" class="key-setup key-setup--gate">
    <p v-if="leftover" class="key-setup__intro">{{ t(inKeychain ? 'key.entryKeychain' : 'key.entryStorage') }} {{ t(ownKeys ? 'key.entryHarmless' : 'key.entryHarmlessOnly') }}</p>
    <p v-else class="key-setup__intro">{{ t(ownKeys ? 'key.offerIntro' : 'key.offerIntroOnly') }}</p>
    <p v-if="error" class="error-text" role="alert">{{ error }}</p>
    <div class="key-setup__actions">
      <template v-if="leftover">
        <button class="button button--primary" type="button" :disabled="busy" @click="skip">{{ t(continueLabel) }}</button>
        <button class="button" type="button" :disabled="busy" @click="begin">{{ t('key.createDrover') }}</button>
      </template>
      <template v-else>
        <button class="button button--primary" type="button" :disabled="busy" @click="begin">{{ t('key.createDrover') }}</button>
        <button class="button" type="button" :disabled="busy" @click="skip">{{ t(continueLabel) }}</button>
      </template>
    </div>
    <p class="muted key-setup__hint">{{ t('key.offerHint') }}</p>
  </div>
  <form v-else class="key-setup" :class="{ 'key-setup--gate': gate }" @submit.prevent="submit">
    <template v-if="creating">
      <p class="key-setup__intro">{{ t('key.createIntro') }}</p>
      <p v-if="fleet.key.needsPassphrase" class="muted">{{ t('key.createPassphrase') }}</p>
      <p v-else class="muted">{{ t(leftover ? 'key.createOverKeychain' : 'key.createKeyring') }}</p>
      <p v-if="leftover && fleet.key.needsPassphrase" class="muted">{{ t('key.overEntry') }}</p>
    </template>
    <p v-else class="key-setup__intro">{{ t('key.unlockIntro') }}</p>

    <div v-if="asksPassphrase" class="key-setup__fields">
      <label class="field">
        <span class="field__label">{{ t('key.passphrase') }}</span>
        <input v-model="passphrase" class="field__input" type="password" autocomplete="off" autofocus />
        <span v-if="creating" class="field__hint">{{ t('key.passphraseHint') }}</span>
      </label>
      <label v-if="creating" class="field">
        <span class="field__label">{{ t('key.passphraseRepeat') }}</span>
        <input v-model="repeat" class="field__input" type="password" autocomplete="off" />
      </label>
      <p v-if="mismatch" class="error-text">{{ t('key.passphraseMismatch') }}</p>
    </div>

    <p v-if="error" class="error-text" role="alert">{{ error }}</p>
    <div class="key-setup__actions">
      <button class="button button--primary" type="submit" :disabled="blocked">{{ t(creating ? 'key.create' : 'key.unlock') }}</button>
      <button v-if="offersImport" class="button" type="button" :disabled="busy" @click="show('import')">{{ t('key.importAction') }}</button>
      <button v-if="gate && unlocking" class="button" type="button" :disabled="busy" @click="skip">{{ t('key.continueOnce') }}</button>
      <button v-else class="button" type="button" :disabled="busy" @click="leave">{{ t(gate ? 'common.back' : 'common.cancel') }}</button>
    </div>
  </form>
</template>

<style lang="scss" scoped src="./KeySetup.scss"></style>
