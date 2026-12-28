<script setup>
import { useI18n } from 'vue-i18n'
import { PRIVACY_PAGE } from '../shared/privacy'
import BaseDialog from './BaseDialog.vue'

const emit = defineEmits(['close'])
const { t } = useI18n()
const sections = ['device', 'sent', 'sharing', 'permissions', 'deletion']
</script>

<template>
  <BaseDialog :title="t('privacy.title')" @close="emit('close')">
    <p>{{ t('privacy.publisher') }}</p>
    <p>{{ t('privacy.summary') }}</p>
    <template v-for="section in sections" :key="section">
      <h3 class="privacy__heading">{{ t(`privacy.${section}Title`) }}</h3>
      <p>{{ t(`privacy.${section}`) }}</p>
    </template>
    <p class="muted">{{ t('privacy.page') }}</p>
    <code class="code-block">{{ PRIVACY_PAGE }}</code>
  </BaseDialog>
</template>

<style lang="scss" scoped src="./PrivacyDialog.scss"></style>
