<script setup>
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { fleet } from '../stores/fleet'
import BaseDialog from './BaseDialog.vue'
import CopyField from './CopyField.vue'
import KeyImport from './KeyImport.vue'

const emit = defineEmits(['close'])
const { t } = useI18n()
const importing = ref(false)
</script>

<template>
  <BaseDialog :title="importing ? t('key.importTitle') : t('key.dialogTitle')" @close="emit('close')">
    <KeyImport v-if="importing" replacing @done="importing = false" @cancel="importing = false" />
    <template v-else>
      <p>{{ t('key.dialogIntro') }}</p>
      <CopyField :value="fleet.key.publicKey || ''" />
      <p class="muted">{{ t('key.installCommand') }}</p>
      <CopyField :value="fleet.key.installCommand || ''" />
    </template>
    <template v-if="!importing" #actions>
      <button v-if="fleet.key.canImport" class="button" type="button" @click="importing = true">{{ t('key.importAction') }}</button>
      <button class="button" type="button" @click="emit('close')">{{ t('common.close') }}</button>
    </template>
  </BaseDialog>
</template>
