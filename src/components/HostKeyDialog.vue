<script setup>
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey } from '../shared/errors'
import { compareFingerprint } from '../shared/fingerprint'
import { addressOf } from '../shared/sharing'
import { actions } from '../stores/fleet'
import BaseDialog from './BaseDialog.vue'
import HostKeyCheck from './HostKeyCheck.vue'

const props = defineProps({
  machine: { type: Object, required: true }
})
const emit = defineEmits(['close'])
const { t } = useI18n()
const presented = ref(null)
const busy = ref(true)
const error = ref('')
const pasted = ref('')
const different = computed(() => Boolean(presented.value) && compareFingerprint(pasted.value, presented.value.fingerprint) === 'different')
const unverified = computed(() => !props.machine.hostKeyFingerprint)

onMounted(async () => {
  try {
    presented.value = await actions.probeMachine(props.machine.host, props.machine.port)
  } catch (err) {
    error.value = t(errorKey(err))
  }
  busy.value = false
})

async function trust() {
  busy.value = true
  error.value = ''
  try {
    await actions.trustHostKey(props.machine.id, presented.value.publicKey)
    emit('close')
  } catch (err) {
    error.value = t(errorKey(err))
  }
  busy.value = false
}
</script>

<template>
  <BaseDialog
    :title="t(unverified ? 'machines.hostKeyNewTitle' : 'machines.hostKeyChangedTitle', { label: machine.label })"
    @close="emit('close')"
  >
    <code class="code-block">{{ addressOf(machine) }}</code>
    <p>{{ t(unverified ? 'machines.hostKeyNewIntro' : 'machines.hostKeyChangedIntro') }}</p>
    <template v-if="!unverified">
      <p class="muted">{{ t('machines.hostKeyKnown') }}</p>
      <code class="code-block">{{ machine.hostKeyFingerprint }}</code>
    </template>
    <HostKeyCheck v-if="presented" v-model:pasted="pasted" :presented="presented" />
    <p v-else-if="busy" class="muted">{{ t('machines.checking') }}</p>
    <p v-if="error" class="error-text" role="alert">{{ error }}</p>
    <template #actions>
      <button class="button" type="button" @click="emit('close')">{{ t('common.cancel') }}</button>
      <button class="button" :class="unverified ? 'button--primary' : 'button--danger'" type="button" :disabled="busy || !presented || different" @click="trust">
        {{ t(unverified ? 'machines.hostKeyNewTrust' : 'machines.hostKeyTrust') }}
      </button>
    </template>
  </BaseDialog>
</template>
