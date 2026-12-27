<script setup>
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey } from '../shared/errors'
import { actions } from '../stores/fleet'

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

const needsPassphrase = computed(
  () => asked.value || filePassphrase.value !== '' || candidates.value.some((candidate) => candidate.path === path.value && candidate.encrypted)
)

watch(
  () => props.refusal,
  (code) => {
    asked.value ||= ['key_file_locked', 'bad_passphrase'].includes(code)
  }
)

function forgetSecret() {
  asked.value = false
  filePassphrase.value = ''
  emit('change')
}

onMounted(async () => {
  try {
    candidates.value = await actions.listKeyCandidates()
  } catch (err) {
    console.error(err)
    error.value = t(errorKey(err))
  }
})
</script>

<template>
  <fieldset v-if="choices && candidates.length" class="key-file-picker__found">
    <legend class="field__label">{{ t('key.importFound') }}</legend>
    <label v-for="candidate in candidates" :key="candidate.path" class="key-file-picker__choice">
      <input v-model="path" type="radio" name="key-candidate" :value="candidate.path" @change="forgetSecret" />
      <span>{{ candidate.name }}</span>
      <span v-if="candidate.encrypted" class="muted">{{ t('key.importEncrypted') }}</span>
    </label>
  </fieldset>

  <label v-if="pathField" class="field">
    <span class="field__label">{{ t('key.importPath') }}</span>
    <input v-model="path" class="field__input" autocapitalize="off" autocorrect="off" spellcheck="false" @input="forgetSecret" />
    <span class="field__hint">{{ t('key.importPathHint') }}</span>
  </label>

  <label v-if="needsPassphrase" class="field">
    <span class="field__label">{{ t('key.importFilePassphrase') }}</span>
    <input v-model="filePassphrase" class="field__input" type="password" autocomplete="off" />
  </label>
  <p v-if="refusal === 'bad_passphrase'" class="muted">{{ t('key.importConvertHint') }}</p>
  <p v-if="error" class="error-text" role="alert">{{ error }}</p>
</template>

<style lang="scss" scoped src="./KeyFilePicker.scss"></style>
