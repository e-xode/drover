<script setup>
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { keySetupTitle } from '../shared/keys'
import { actions, fleet } from '../stores/fleet'
import BaseDialog from './BaseDialog.vue'
import CopyField from './CopyField.vue'
import KeyImport from './KeyImport.vue'
import KeySetup from './KeySetup.vue'

const emit = defineEmits(['close'])
const { t } = useI18n()
const mode = ref('form')
const settingUp = computed(() => fleet.key.state !== 'ready')
const importing = computed(() => !settingUp.value && mode.value === 'import')
const title = computed(() => keySetupTitle(fleet.key.state, mode.value, { keyError: fleet.keyError, key: fleet.key }))

watch(settingUp, () => {
  mode.value = 'form'
})

onMounted(async () => {
  if (!settingUp.value) {
    return
  }
  try {
    await actions.refreshKey()
  } catch (err) {
    console.error(err)
  }
})
</script>

<template>
  <BaseDialog :title="t(title)" @close="emit('close')">
    <KeySetup v-if="settingUp" v-model:mode="mode" @cancel="emit('close')" />
    <KeyImport v-else-if="importing" replacing @done="mode = 'form'" @cancel="mode = 'form'" />
    <template v-else>
      <p>{{ t('key.dialogIntro') }}</p>
      <CopyField :value="fleet.key.publicKey || ''" />
      <p class="muted">{{ t('key.installCommand') }}</p>
      <CopyField :value="fleet.key.installCommand || ''" />
      <p v-if="fleet.key.deviceLock" class="muted">{{ t('key.lockNote') }}</p>
    </template>
    <template v-if="!settingUp && !importing" #actions>
      <button v-if="fleet.key.canImport" class="button" type="button" @click="mode = 'import'">{{ t('key.importAction') }}</button>
      <button class="button" type="button" @click="emit('close')">{{ t('common.close') }}</button>
    </template>
  </BaseDialog>
</template>
