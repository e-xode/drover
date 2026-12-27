<script setup>
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey, normalizeError } from '../shared/errors'
import { isKeySelectionComplete, newKeySelection } from '../shared/keys'
import { actions } from '../stores/fleet'
import BaseDialog from './BaseDialog.vue'
import CopyField from './CopyField.vue'
import KeyChoice from './KeyChoice.vue'

const props = defineProps({
  machine: { type: Object, required: true }
})
const emit = defineEmits(['close'])
const { t } = useI18n()
const selection = ref(newKeySelection(props.machine.key))
const installCommand = ref('')
const refusal = ref('')
const error = ref('')
const busy = ref(false)
const revision = ref(0)

const complete = computed(() => isKeySelectionComplete(selection.value))

function forget() {
  installCommand.value = ''
  refusal.value = ''
  error.value = ''
}

async function apply() {
  busy.value = true
  forget()
  try {
    const key = await actions.resolveKey(selection.value)
    selection.value = newKeySelection(key.name)
    revision.value += 1
    await actions.setMachineKey(props.machine.id, key.name)
    installCommand.value = key.installCommand
  } catch (err) {
    console.error(err)
    refusal.value = normalizeError(err).code
    error.value = t(errorKey(err))
  }
  busy.value = false
}
</script>

<template>
  <BaseDialog :title="t('machines.keyTitle', { label: machine.label })" @close="emit('close')">
    <form id="machine-key-form" @submit.prevent="apply">
      <KeyChoice :key="revision" v-model="selection" :refusal="refusal" @change="forget" />
    </form>
    <template v-if="installCommand">
      <p class="muted">{{ t('machines.authorizeIntro') }}</p>
      <CopyField :value="installCommand" />
    </template>
    <p v-if="error" class="error-text" role="alert">{{ error }}</p>
    <template #actions>
      <button class="button" type="button" @click="emit('close')">{{ t('common.close') }}</button>
      <button class="button button--primary" type="submit" form="machine-key-form" :disabled="busy || !complete">{{ t('key.importSubmit') }}</button>
    </template>
  </BaseDialog>
</template>
