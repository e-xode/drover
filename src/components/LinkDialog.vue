<script setup>
import { onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { guardedFromNow } from '../shared/tapGuard'
import BaseDialog from './BaseDialog.vue'

defineProps({
  address: { type: String, required: true },
  host: { type: String, required: true },
  alone: { type: String, default: null }
})
const emit = defineEmits(['open', 'close'])
const { t } = useI18n()
const cancel = ref(null)

const open = guardedFromNow((address) => emit('open', address))

onMounted(() => cancel.value.focus())
</script>

<template>
  <BaseDialog :title="t('link.title')" @close="emit('close')">
    <p>{{ t('link.differs') }}</p>
    <p class="muted">{{ t('link.host') }}</p>
    <code class="code-block">{{ host }}</code>
    <p class="muted">{{ t('link.address') }}</p>
    <code class="code-block">{{ address }}</code>
    <template v-if="alone">
      <p class="muted">{{ t('link.alone') }}</p>
      <code class="code-block">{{ alone }}</code>
    </template>
    <template #actions>
      <button ref="cancel" class="button" type="button" @click="emit('close')">{{ t('common.cancel') }}</button>
      <button v-if="alone" class="button" type="button" @click="open(alone)">{{ t('link.openAlone') }}</button>
      <button class="button button--primary" type="button" @click="open(address)">{{ t('link.open') }}</button>
    </template>
  </BaseDialog>
</template>
