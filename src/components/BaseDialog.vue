<script setup>
import AppIcon from './AppIcon.vue'
import { onBeforeUnmount, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useCover } from '../shared/overlays'
import { useBackLayer } from '../shared/useBackLayer'

const props = defineProps({
  title: { type: String, required: true },
  dismissible: { type: Boolean, default: true }
})
const emit = defineEmits(['close'])
const { t } = useI18n()
const body = ref(null)

useCover()

useBackLayer(
  () => props.dismissible,
  () => emit('close')
)

function onKeydown(event) {
  if (event.key === 'Escape') {
    emit('close')
  }
}

onMounted(() => {
  window.addEventListener('keydown', onKeydown)
  body.value?.querySelector('input, textarea, select, button')?.focus()
})
onBeforeUnmount(() => window.removeEventListener('keydown', onKeydown))
</script>

<template>
  <div class="dialog" role="dialog" aria-modal="true" :aria-label="title">
    <div class="dialog__panel">
      <header class="dialog__header">
        <h2 class="dialog__title">{{ title }}</h2>
        <button v-if="dismissible" class="button button--ghost button--icon" type="button" :aria-label="t('common.close')" @click="emit('close')"><AppIcon name="close" /></button>
      </header>
      <div ref="body" class="dialog__body scroll-edge">
        <slot />
      </div>
      <footer v-if="$slots.actions" class="dialog__actions">
        <slot name="actions" />
      </footer>
    </div>
  </div>
</template>

<style lang="scss" scoped src="./BaseDialog.scss"></style>
