<script setup>
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey, normalizeError } from '../shared/errors'
import { actions, fleet } from '../stores/fleet'
import KeyFilePicker from './KeyFilePicker.vue'

const MIN_PASSPHRASE = 8

const props = defineProps({
  replacing: { type: Boolean, default: false }
})
const emit = defineEmits(['done', 'cancel'])
const { t } = useI18n()
const path = ref('')
const filePassphrase = ref('')
const passphrase = ref('')
const repeat = ref('')
const confirmed = ref(false)
const refusal = ref('')
const busy = ref(false)
const error = ref('')

const leftover = computed(() => fleet.key.state === 'unreadable')
const mismatch = computed(() => repeat.value !== '' && repeat.value !== passphrase.value)
const blocked = computed(
  () =>
    busy.value ||
    !path.value.trim() ||
    (props.replacing && !confirmed.value) ||
    (fleet.key.needsPassphrase && (passphrase.value.length < MIN_PASSPHRASE || repeat.value !== passphrase.value))
)

function forgetRefusal() {
  refusal.value = ''
  error.value = ''
}

async function submit() {
  busy.value = true
  refusal.value = ''
  error.value = ''
  const shown = leftover.value ? fleet.key.state : ''
  try {
    await actions.importKey(
      {
        path: path.value,
        filePassphrase: filePassphrase.value,
        passphrase: fleet.key.needsPassphrase ? passphrase.value : null,
        replace: props.replacing
      },
      shown
    )
    emit('done')
  } catch (err) {
    console.error(err)
    confirmed.value = false
    refusal.value = normalizeError(err).code
    error.value = t(errorKey(err))
  }
  busy.value = false
}
</script>

<template>
  <form class="key-import" @submit.prevent="submit">
    <p>{{ t('key.importIntro') }}</p>
    <p v-if="!fleet.key.needsPassphrase && !fleet.key.deviceLock" class="muted">{{ t('key.importUnprotected') }}</p>

    <KeyFilePicker v-model:path="path" v-model:file-passphrase="filePassphrase" :refusal="refusal" @change="forgetRefusal" />

    <template v-if="fleet.key.needsPassphrase">
      <label class="field">
        <span class="field__label">{{ t('key.importStorePassphrase') }}</span>
        <input v-model="passphrase" class="field__input" type="password" autocomplete="off" />
        <span class="field__hint">{{ t('key.passphraseHint') }}</span>
      </label>
      <label class="field">
        <span class="field__label">{{ t('key.passphraseRepeat') }}</span>
        <input v-model="repeat" class="field__input" type="password" autocomplete="off" />
      </label>
      <p v-if="mismatch" class="error-text">{{ t('key.passphraseMismatch') }}</p>
    </template>

    <label v-if="replacing" class="key-import__choice">
      <input v-model="confirmed" type="checkbox" />
      <span>{{ t(leftover ? 'key.replaceEntryConfirm' : 'key.replaceConfirm') }}</span>
    </label>

    <p v-if="error" class="error-text" role="alert">{{ error }}</p>
    <div class="key-import__actions">
      <button class="button" type="button" :disabled="busy" @click="emit('cancel')">{{ t('common.back') }}</button>
      <button class="button button--primary" type="submit" :disabled="blocked">{{ t('key.importSubmit') }}</button>
    </div>
  </form>
</template>

<style lang="scss" scoped src="./KeyImport.scss"></style>
