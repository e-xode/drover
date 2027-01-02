<script setup>
import { useI18n } from 'vue-i18n'
import BaseDialog from './BaseDialog.vue'
import PrivacyText from './PrivacyText.vue'

const emit = defineEmits(['close'])
const { t } = useI18n()
</script>

<template>
  <BaseDialog :title="t('privacy.title')" @close="emit('close')">
    <PrivacyText />
  </BaseDialog>
</template>
