<script setup>
import { computed, onMounted, ref } from 'vue'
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
const FOUND = 'found:'
const keys = ref([])
const found = ref([])
const error = ref('')

const missing = computed(() => (selection.value.missing ? selection.value.choice : ''))
const canPick = computed(() => fleet.key.canImport && !fleet.key.needsPassphrase)
const DEVICE_KEY_LABELS = { ready: 'key.choiceDefault', missing: 'key.choiceDefaultMissing', unreadable: 'key.choiceDefaultMissing' }
const deviceKeyLabel = computed(() => (!fleet.keyError && DEVICE_KEY_LABELS[fleet.key.state]) || 'key.choiceDefaultUnavailable')
const shown = computed(() => canPick.value || keys.value.length > 0 || Boolean(missing.value) || fleet.key.state !== 'ready')

const value = computed({
  get: () => (selection.value.listed ? `${FOUND}${selection.value.path}` : selection.value.choice),
  set: (next) => {
    const listed = next.startsWith(FOUND)
    selection.value = {
      choice: listed ? IMPORT_KEY : next,
      path: listed ? next.slice(FOUND.length) : '',
      filePassphrase: '',
      listed
    }
    emit('change')
  }
})

onMounted(async () => {
  try {
    keys.value = await actions.listKeys()
    const { choice } = selection.value
    if (choice && choice !== IMPORT_KEY && !keys.value.some((key) => key.name === choice)) {
      selection.value = { ...selection.value, missing: true }
    }
    if (canPick.value && !fleet.key.deviceLock) {
      found.value = await actions.listKeyCandidates()
    }
  } catch (err) {
    console.error(err)
    error.value = t(errorKey(err))
  }
})
</script>

<template>
  <label v-if="shown" class="field">
    <span class="field__label">{{ t('key.choice') }}</span>
    <select v-model="value" class="field__input">
      <option v-if="missing" :value="missing" disabled>{{ t('key.missing', { name: missing }) }}</option>
      <option value="">{{ t(deviceKeyLabel) }}</option>
      <optgroup v-if="keys.length" :label="t('key.groupStored')">
        <option v-for="key in keys" :key="key.name" :value="key.name">{{ key.name }}</option>
      </optgroup>
      <optgroup v-if="found.length" :label="t('key.groupFound')">
        <option v-for="candidate in found" :key="candidate.path" :value="`${FOUND}${candidate.path}`">{{ candidate.name }}</option>
      </optgroup>
      <option v-if="canPick" :value="IMPORT_KEY">{{ t(fleet.key.deviceLock ? 'key.choicePick' : 'key.choiceImport') }}</option>
    </select>
  </label>
  <template v-if="selection.choice === IMPORT_KEY">
    <p v-if="!fleet.key.deviceLock" class="muted">{{ t('key.importUnprotected') }}</p>
    <KeyFilePicker
      :key="selection.listed ? selection.path : IMPORT_KEY"
      v-model:path="selection.path"
      v-model:file-passphrase="selection.filePassphrase"
      :refusal="refusal"
      :choices="false"
      :path-field="!selection.listed"
      @change="emit('change')"
    />
  </template>
  <p v-if="error" class="error-text" role="alert">{{ error }}</p>
</template>
