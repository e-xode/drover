<script setup>
import { useI18n } from 'vue-i18n'
import AppIcon from './AppIcon.vue'

defineProps({
  spot: { type: Object, required: true },
  mic: { type: Boolean, default: false },
  listening: { type: Boolean, default: false },
  frozen: { type: Boolean, default: false },
  stop: { type: Boolean, default: false },
  stopRests: { type: Boolean, default: false }
})
const emit = defineEmits(['dictate', 'stop'])
const { t } = useI18n()
</script>

<template>
  <div class="prompt-spot" :class="{ 'prompt-spot--frozen': frozen }" :style="{ top: `${spot.top}px`, right: `${spot.right}px` }">
    <button v-if="stop" class="prompt-spot__button prompt-spot__stop" type="button" :disabled="frozen || stopRests" :title="t('prompt.stop')" :aria-label="t('prompt.stop')" @mousedown.prevent @click="emit('stop')">
      <AppIcon name="stop" />
    </button>
    <button
      v-if="mic"
      class="prompt-spot__button prompt-spot__mic"
      :class="{ 'prompt-spot__mic--listening': listening }"
      type="button"
      :disabled="frozen || listening"
      :title="t('prompt.dictate')"
      :aria-label="t('prompt.dictate')"
      @mousedown.prevent
      @click="emit('dictate')"
    >
      <AppIcon name="mic" />
    </button>
  </div>
</template>

<style lang="scss" scoped src="./PromptSpot.scss"></style>
