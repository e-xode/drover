<script setup>
import { onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { guardedFromNow } from '../shared/tapGuard'
import BaseDialog from './BaseDialog.vue'

defineProps({
  host: { type: String, default: '' },
  desk: { type: Boolean, default: false },
  spoken: { type: Boolean, default: false },
  watched: { type: Boolean, default: false }
})
const emit = defineEmits(['start', 'close'])
const { t } = useI18n()
const cancel = ref(null)

const start = guardedFromNow(() => emit('start'))

onMounted(() => cancel.value.focus())
</script>

<template>
  <BaseDialog :title="t('listening.title')" @close="emit('close')">
    <p>{{ t('listening.how') }}</p>
    <p v-if="host">{{ t('listening.host', { host }) }}</p>
    <p v-if="spoken">{{ t(watched ? 'listening.spokenWatched' : 'listening.spoken') }}</p>
    <p class="muted">{{ t(desk ? 'listening.endDesktop' : 'listening.end') }}</p>
    <template #actions>
      <button ref="cancel" class="button" type="button" @click="emit('close')">{{ t('common.cancel') }}</button>
      <button class="button button--primary" type="button" @click="start">{{ t('listening.start') }}</button>
    </template>
  </BaseDialog>
</template>
