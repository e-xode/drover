<script setup>
import { useI18n } from 'vue-i18n'
import { guardedFromNow } from '../shared/tapGuard'
import AppIcon from './AppIcon.vue'

defineProps({
  reason: { type: String, required: true }
})
const emit = defineEmits(['discard'])
const { t } = useI18n()
const close = guardedFromNow(() => emit('discard'))
</script>

<template>
  <div class="kept-notice" role="status">
    <span class="kept-notice__reason">{{ t(`prompt.kept.${reason}`) }}</span>
    <button class="button button--ghost button--icon kept-notice__close" type="button" :data-tip="t('prompt.discard')" :aria-label="t('prompt.discard')" @mousedown.prevent @click="close">
      <AppIcon name="close" />
    </button>
  </div>
</template>

<style lang="scss" scoped src="./KeptNotice.scss"></style>
