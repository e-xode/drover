<script setup>
import AppIcon from './AppIcon.vue'
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useCover } from '../shared/overlays'
import { useBackLayer } from '../shared/useBackLayer'

const props = defineProps({
  title: { type: String, required: true },
  back: { type: String, default: '' },
  dismissible: { type: Boolean, default: true }
})
const emit = defineEmits(['close', 'back'])
const { t } = useI18n()
const body = ref(null)
const backButton = ref(null)

useCover()

function dismiss() {
  emit(props.back ? 'back' : 'close')
}

useBackLayer(() => props.dismissible, dismiss)

function onKeydown(event) {
  if (event.key === 'Escape') {
    dismiss()
  }
}

watch(
  () => props.back,
  async (label) => {
    await nextTick()
    if (label) {
      body.value.scrollTop = 0
      backButton.value?.focus()
    }
  }
)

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
        <button v-if="back" ref="backButton" class="button button--ghost button--icon dialog__back" type="button" :aria-label="back" @click="emit('back')"><AppIcon class="dialog__back-mark" name="chevron" /></button>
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
