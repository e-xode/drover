<script setup>
import { onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey } from '../shared/errors'
import { IMPORT_KEY } from '../shared/keys'
import { actions, fleet } from '../stores/fleet'
import KeyFilePicker from './KeyFilePicker.vue'

defineProps({
  refusal: { type: String, default: '' }
})
const selection = defineModel({ type: Object, required: true })
const emit = defineEmits(['change'])
const { t } = useI18n()
const keys = ref([])
const error = ref('')

onMounted(async () => {
  try {
    keys.value = await actions.listKeys()
  } catch (err) {
    console.error(err)
    error.value = t(errorKey(err))
  }
})
</script>

<template>
  <label class="field">
    <span class="field__label">{{ t('key.choice') }}</span>
    <select v-model="selection.choice" class="field__input" @change="emit('change')">
      <option value="">{{ t('key.choiceDefault') }}</option>
      <option v-for="key in keys" :key="key.name" :value="key.name">{{ key.name }}</option>
      <option v-if="fleet.key.canImport && !fleet.key.needsPassphrase" :value="IMPORT_KEY">{{ t('key.choiceImport') }}</option>
    </select>
  </label>
  <p v-if="selection.choice === IMPORT_KEY" class="muted">{{ t('key.importUnprotected') }}</p>
  <KeyFilePicker
    v-if="selection.choice === IMPORT_KEY"
    v-model:path="selection.path"
    v-model:file-passphrase="selection.filePassphrase"
    :refusal="refusal"
    @change="emit('change')"
  />
  <p v-if="error" class="error-text" role="alert">{{ error }}</p>
</template>
