<script setup>
import { onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { guardedFromNow } from '../shared/tapGuard'
import BaseDialog from './BaseDialog.vue'

defineProps({
  keyword: { type: String, required: true }
})
const emit = defineEmits(['start', 'close'])
const { t } = useI18n()
const cancel = ref(null)

const start = guardedFromNow(() => emit('start'))

onMounted(() => cancel.value.focus())
</script>

<template>
  <BaseDialog :title="t('handsFree.title')" @close="emit('close')">
    <p>{{ t('handsFree.how', { keyword }) }}</p>
    <p>{{ t('handsFree.cancel') }}</p>
    <p class="muted">{{ t('handsFree.limits') }}</p>
    <template #actions>
      <button ref="cancel" class="button" type="button" @click="emit('close')">{{ t('common.cancel') }}</button>
      <button class="button button--primary" type="button" @click="start">{{ t('handsFree.start') }}</button>
    </template>
  </BaseDialog>
</template>
