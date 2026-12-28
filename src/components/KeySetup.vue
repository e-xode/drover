<script setup>
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey, normalizeError } from '../shared/errors'
import { actions, fleet } from '../stores/fleet'
import KeyImport from './KeyImport.vue'

const MIN_PASSPHRASE = 8

const props = defineProps({
  gate: { type: Boolean, default: false }
})
const mode = defineModel('mode', { type: String, default: 'form' })
const { t } = useI18n()
const passphrase = ref('')
const repeat = ref('')
const busy = ref(false)
const error = ref('')

const state = computed(() => fleet.key.state)
const replacing = computed(() => mode.value === 'replace')
const creating = computed(() => state.value === 'missing' || replacing.value)
const unlocking = computed(() => state.value === 'locked')
const asksPassphrase = computed(() => fleet.key.needsPassphrase && (creating.value || unlocking.value))
const mismatch = computed(() => creating.value && repeat.value !== '' && repeat.value !== passphrase.value)
const blocked = computed(
  () => busy.value || (asksPassphrase.value && (passphrase.value.length < MIN_PASSPHRASE || (creating.value && repeat.value !== passphrase.value)))
)
const offersImport = computed(() => fleet.key.canImport && !(props.gate && state.value === 'missing'))
const hint = computed(() => (fleet.key.canImport && !fleet.key.needsPassphrase ? 'key.skipHint' : 'key.skipHintLater'))
const submitLabel = computed(() => {
  if (replacing.value) {
    return 'key.replaceNewSubmit'
  }
  return { missing: 'key.create', locked: 'key.unlock' }[state.value] || 'key.replaceNew'
})

function show(next) {
  error.value = ''
  passphrase.value = ''
  repeat.value = ''
  mode.value = next
}

async function readAgain() {
  try {
    await actions.refreshKey()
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

async function submit() {
  if (state.value === 'unreadable' && !replacing.value) {
    show('replace')
    return
  }
  busy.value = true
  error.value = ''
  try {
    if (creating.value) {
      await actions.createKey(fleet.key.needsPassphrase ? passphrase.value : null, replacing.value)
    } else {
      await actions.unlockKey(passphrase.value)
    }
    show('form')
  } catch (err) {
    console.error(err)
    await refused(err)
  }
  busy.value = false
}

function skip() {
  return actions.skipKey()
}
</script>

<template>
  <div v-if="fleet.keyError" class="key-setup" :class="{ 'key-setup--gate': gate }">
    <p class="error-text" role="alert">{{ t(errorKey(fleet.keyError)) }}</p>
    <p class="muted">{{ t('key.storeUnavailable') }}</p>
    <div class="key-setup__actions">
      <button class="button" type="button" :disabled="busy" @click="retry">{{ t('common.retry') }}</button>
    </div>
  </div>
  <KeyImport v-else-if="mode === 'import'" :replacing="state !== 'missing'" @done="show('form')" @cancel="show('form')" />
  <form v-else class="key-setup" :class="{ 'key-setup--gate': gate }" @submit.prevent="submit">
    <p v-if="replacing" class="key-setup__intro">{{ t('key.replaceNewConfirm') }}</p>
    <p v-else-if="state === 'missing'" class="key-setup__intro">{{ t('key.createIntro') }}</p>
    <p v-else-if="state === 'locked'" class="key-setup__intro">{{ t('key.unlockIntro') }}</p>
    <p v-else class="key-setup__intro">{{ t('key.unreadableIntro') }}</p>
    <p v-if="creating" class="muted">{{ fleet.key.needsPassphrase ? t('key.createPassphrase') : t('key.createKeyring') }}</p>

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
      <template v-if="replacing">
        <button class="button" type="button" :disabled="busy" @click="show('form')">{{ t('common.back') }}</button>
        <button class="button button--danger" type="submit" :disabled="blocked">{{ t(submitLabel) }}</button>
      </template>
      <template v-else>
        <button class="button button--primary" type="submit" :disabled="blocked">{{ t(submitLabel) }}</button>
        <button v-if="offersImport" class="button" type="button" :disabled="busy" @click="show('import')">{{ t('key.importAction') }}</button>
        <button v-if="gate" class="button button--ghost key-setup__skip" type="button" :disabled="busy" @click="skip">{{ t('key.skip') }}</button>
      </template>
    </div>
    <p v-if="gate && state === 'missing'" class="muted key-setup__hint">{{ t(hint) }}</p>
  </form>
</template>

<style lang="scss" scoped src="./KeySetup.scss"></style>
