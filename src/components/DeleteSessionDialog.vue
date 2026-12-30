<script setup>
import { onBeforeUnmount, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { errorKey } from '../shared/errors'
import { actions } from '../stores/fleet'
import BaseDialog from './BaseDialog.vue'

const props = defineProps({
  session: { type: Object, required: true }
})
const emit = defineEmits(['close'])
const { t } = useI18n()
const cancel = ref(null)
const busy = ref(false)
const failure = ref('')
const opener = document.activeElement

async function remove() {
  busy.value = true
  failure.value = ''
  try {
    await actions.deleteSession(props.session.machineId, props.session.name)
    emit('close')
  } catch (err) {
    console.error(err)
    failure.value = errorKey(err)
    busy.value = false
  }
}

function close() {
  if (!busy.value) {
    emit('close')
  }
}

onMounted(() => cancel.value?.focus())
onBeforeUnmount(() => {
  if (opener?.isConnected) {
    opener.focus()
  }
})
</script>

<template>
  <BaseDialog :title="t('sessions.deleteTitle', { name: session.label })" :dismissible="!busy" @close="close">
    <p class="delete-session__text">{{ t('sessions.deleteText', { count: session.tabs }, session.tabs) }}</p>
    <p v-if="failure" class="error-text delete-session__text" role="alert">{{ t(failure) }}</p>
    <template #actions>
      <button ref="cancel" class="button" type="button" :disabled="busy" @click="close">{{ t('common.cancel') }}</button>
      <button class="button button--danger" type="button" :disabled="busy" @click="remove">{{ t('sessions.deleteConfirm') }}</button>
    </template>
  </BaseDialog>
</template>

<style lang="scss" scoped src="./DeleteSessionDialog.scss"></style>
