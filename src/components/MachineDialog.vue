<script setup>
import { computed, reactive, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey, normalizeError } from '../shared/errors'
import { isKeySelectionComplete, newKeySelection } from '../shared/keys'
import { actions } from '../stores/fleet'
import BaseDialog from './BaseDialog.vue'
import CopyField from './CopyField.vue'
import DeviceKeyDialog from './DeviceKeyDialog.vue'
import KeyChoice from './KeyChoice.vue'

const emit = defineEmits(['close'])
const { t } = useI18n()
const form = reactive({ label: '', host: '', port: 22, user: '' })
const hostKey = ref(null)
const selection = ref(newKeySelection())
const machineKey = ref(null)
const refusal = ref('')
const busy = ref(false)
const showingKey = ref(false)
const error = ref('')

const incomplete = computed(() => !isKeySelectionComplete(selection.value) || !form.label.trim() || !form.host.trim() || !form.user.trim() || !(form.port > 0 && form.port < 65536))
async function run(job) {
  busy.value = true
  error.value = ''
  refusal.value = ''
  try {
    await job()
  } catch (err) {
    console.error(err)
    refusal.value = normalizeError(err).code
    error.value = t(errorKey(err))
  }
  busy.value = false
}

function check() {
  return run(async () => {
    machineKey.value = await actions.previewKey(selection.value)
    hostKey.value = await actions.probeMachine(form.host.trim(), Number(form.port))
  })
}

function trust() {
  return run(async () => {
    await actions.addMachineWithKey(
      { label: form.label.trim(), host: form.host.trim(), port: Number(form.port), user: form.user.trim() },
      hostKey.value.publicKey,
      selection.value
    )
    emit('close')
  })
}
</script>

<template>
  <DeviceKeyDialog v-if="showingKey" @close="showingKey = false" />
  <BaseDialog v-else :title="hostKey ? t('machines.fingerprintTitle') : t('machines.add')" @close="emit('close')">
    <form v-if="!hostKey" id="machine-form" @submit.prevent="check">
      <label class="field">
        <span class="field__label">{{ t('machines.label') }}</span>
        <input v-model="form.label" class="field__input" :placeholder="t('machines.labelPlaceholder')" maxlength="64" />
      </label>
      <label class="field">
        <span class="field__label">{{ t('machines.host') }}</span>
        <input v-model="form.host" class="field__input" autocapitalize="off" autocorrect="off" spellcheck="false" />
      </label>
      <label class="field">
        <span class="field__label">{{ t('machines.user') }}</span>
        <input v-model="form.user" class="field__input" autocapitalize="off" autocorrect="off" spellcheck="false" />
      </label>
      <label class="field">
        <span class="field__label">{{ t('machines.port') }}</span>
        <input v-model.number="form.port" class="field__input" type="number" min="1" max="65535" />
      </label>
      <KeyChoice v-model="selection" :refusal="refusal" @change="refusal = ''" />
      <button v-if="!selection.choice" class="button button--ghost" type="button" @click="showingKey = true">{{ t('key.show') }}</button>
    </form>
    <template v-else>
      <p>{{ t('machines.fingerprintIntro') }}</p>
      <code class="code-block">{{ t('machines.fingerprintCommand') }}</code>
      <code class="code-block machine-dialog__fingerprint">{{ hostKey.algorithm }} {{ hostKey.fingerprint }}</code>
      <h3 class="machine-dialog__subtitle">{{ t('machines.authorizeTitle') }}</h3>
      <p class="muted">{{ t('machines.authorizeIntro') }}</p>
      <CopyField :value="machineKey.installCommand" />
    </template>
    <p v-if="busy && !hostKey" class="muted">{{ t('machines.checking') }}</p>
    <p v-if="error" class="error-text" role="alert">{{ error }}</p>
    <template #actions>
      <template v-if="!hostKey">
        <button class="button" type="button" @click="emit('close')">{{ t('common.cancel') }}</button>
        <button class="button button--primary" type="submit" form="machine-form" :disabled="busy || incomplete">{{ t('machines.check') }}</button>
      </template>
      <template v-else>
        <button class="button" type="button" :disabled="busy" @click="hostKey = null">{{ t('common.back') }}</button>
        <button class="button button--primary" type="button" :disabled="busy" @click="trust">{{ t('machines.trust') }}</button>
      </template>
    </template>
  </BaseDialog>
</template>

<style lang="scss" scoped src="./MachineDialog.scss"></style>
