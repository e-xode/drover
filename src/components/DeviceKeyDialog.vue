<script setup>
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { fleet } from '../stores/fleet'
import BaseDialog from './BaseDialog.vue'
import CopyField from './CopyField.vue'

const emit = defineEmits(['close'])
const { t } = useI18n()
const installCommand = computed(
  () => `mkdir -p ~/.ssh && chmod 700 ~/.ssh && echo '${fleet.key.publicKey}' >> ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys`
)
</script>

<template>
  <BaseDialog :title="t('key.dialogTitle')" @close="emit('close')">
    <p>{{ t('key.dialogIntro') }}</p>
    <CopyField :value="fleet.key.publicKey || ''" />
    <p class="muted">{{ t('key.installCommand') }}</p>
    <CopyField :value="installCommand" />
    <template #actions>
      <button class="button" type="button" @click="emit('close')">{{ t('common.close') }}</button>
    </template>
  </BaseDialog>
</template>
