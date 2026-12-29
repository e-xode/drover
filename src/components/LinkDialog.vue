<script setup>
import { onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import BaseDialog from './BaseDialog.vue'

defineProps({
  address: { type: String, required: true },
  host: { type: String, required: true }
})
const emit = defineEmits(['open', 'close'])
const { t } = useI18n()
const cancel = ref(null)

onMounted(() => cancel.value.focus())
</script>

<template>
  <BaseDialog :title="t('link.title')" @close="emit('close')">
    <p>{{ t('link.differs') }}</p>
    <p class="muted">{{ t('link.host') }}</p>
    <code class="code-block">{{ host }}</code>
    <p class="muted">{{ t('link.address') }}</p>
    <code class="code-block">{{ address }}</code>
    <template #actions>
      <button ref="cancel" class="button" type="button" @click="emit('close')">{{ t('common.cancel') }}</button>
      <button class="button button--primary" type="button" @click="emit('open')">{{ t('link.open') }}</button>
    </template>
  </BaseDialog>
</template>
