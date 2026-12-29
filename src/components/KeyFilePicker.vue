<script setup>
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey } from '../shared/errors'
import { actions, fleet } from '../stores/fleet'

const props = defineProps({
  refusal: { type: String, default: '' },
  choices: { type: Boolean, default: true },
  pathField: { type: Boolean, default: true }
})
const path = defineModel('path', { type: String, required: true })
const filePassphrase = defineModel('filePassphrase', { type: String, required: true })
const emit = defineEmits(['change'])
const { t } = useI18n()
const candidates = ref([])
const asked = ref(false)
const error = ref('')
const picked = ref(null)
const picking = ref(false)
const picks = computed(() => Boolean(fleet.key.deviceLock))
const print = computed(() => [picked.value?.algorithm, picked.value?.fingerprint].filter(Boolean).join(' · '))

const needsPassphrase = computed(
  () =>
    asked.value ||
    filePassphrase.value !== '' ||
    Boolean(picked.value?.encrypted) ||
    candidates.value.some((candidate) => candidate.path === path.value && candidate.encrypted)
)

watch(
  () => props.refusal,
  (code) => {
    asked.value ||= ['key_file_locked', 'bad_passphrase'].includes(code)
  }
)

watch(path, (value) => {
  if (!value) {
    picked.value = null
  }
})

function forgetSecret() {
  asked.value = false
  filePassphrase.value = ''
  emit('change')
}

async function pick() {
  picking.value = true
  error.value = ''
  try {
    const chosen = await actions.pickKey()
    if (chosen) {
      picked.value = chosen
      path.value = chosen.path
      forgetSecret()
    }
  } catch (err) {
    console.error(err)
    picked.value = null
    path.value = ''
    error.value = t(errorKey(err))
  }
  picking.value = false
}

async function dropPicked() {
  try {
    await actions.dropPickedKey()
  } catch (err) {
    console.error(err)
  }
}

onMounted(async () => {
  if (picks.value) {
    return
  }
  try {
    candidates.value = await actions.listKeyCandidates()
  } catch (err) {
    console.error(err)
    error.value = t(errorKey(err))
  }
})

onBeforeUnmount(() => {
  if (picks.value) {
    dropPicked()
  }
})
</script>

<template>
  <fieldset v-if="!picks && choices && candidates.length" class="key-file-picker__found">
    <legend class="field__label">{{ t('key.importFound') }}</legend>
    <label v-for="candidate in candidates" :key="candidate.path" class="key-file-picker__choice">
      <input v-model="path" type="radio" name="key-candidate" :value="candidate.path" @change="forgetSecret" />
      <span>{{ candidate.name }}</span>
      <span v-if="candidate.encrypted" class="muted">{{ t('key.importEncrypted') }}</span>
    </label>
  </fieldset>

  <template v-if="picks">
    <div v-if="picked" class="key-file-picker__picked">
      <span class="key-file-picker__file">
        <span class="key-file-picker__name">{{ picked.name }}</span>
        <span v-if="print" class="key-file-picker__print muted">{{ print }}</span>
      </span>
      <button class="button" type="button" :disabled="picking" @click="pick">{{ t('key.pickChange') }}</button>
    </div>
    <button v-else class="button key-file-picker__pick" type="button" :disabled="picking" @click="pick">{{ t('key.pick') }}</button>
    <p v-if="!choices" class="muted">{{ t('key.pickHint') }}</p>
  </template>

  <label v-else-if="pathField" class="field">
    <span class="field__label">{{ t('key.importPath') }}</span>
    <input v-model="path" class="field__input" autocapitalize="off" autocorrect="off" spellcheck="false" @input="forgetSecret" />
    <span class="field__hint">{{ t('key.importPathHint') }}</span>
  </label>

  <label v-if="needsPassphrase" class="field">
    <span class="field__label">{{ t('key.importFilePassphrase') }}</span>
    <input v-model="filePassphrase" class="field__input" type="password" autocomplete="off" />
    <span v-if="picks" class="field__hint">{{ t('key.pickPassphraseHint') }}</span>
  </label>
  <p v-if="refusal === 'bad_passphrase'" class="muted">{{ t('key.importConvertHint') }}</p>
  <p v-if="error" class="error-text" role="alert">{{ error }}</p>
</template>

<style lang="scss" scoped src="./KeyFilePicker.scss"></style>
