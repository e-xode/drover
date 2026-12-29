<script setup>
import { computed, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { controlPlace, controlStyle, patchStyle } from '../shared/promptControl'
import { useSpotPresses } from '../shared/useSpotPresses'
import AppIcon from './AppIcon.vue'

const props = defineProps({
  spot: { type: Object, default: null },
  listening: { type: Boolean, default: false },
  recording: { type: Boolean, default: false },
  frozen: { type: Boolean, default: false },
  paired: { type: Boolean, default: false },
  sendable: { type: Boolean, default: false },
  sending: { type: Boolean, default: false }
})
const emit = defineEmits(['dictate', 'stop', 'send'])
const { t } = useI18n()
const last = shallowRef(null)
watch(
  () => props.spot,
  (spot) => {
    if (spot) {
      last.value = spot
    }
  },
  { immediate: true }
)
const { shown, mic, arrow } = useSpotPresses({
  live: () => ({
    place: controlPlace({ spot: props.spot, last: last.value, recording: props.recording }),
    recording: props.recording,
    paired: props.paired || props.sendable,
    arrow: props.sendable && !props.listening
  }),
  dictate: () => emit('dictate'),
  stop: () => emit('stop'),
  send: () => emit('send')
})
const label = computed(() => t(shown.value.recording ? 'prompt.stop' : 'prompt.dictate'))
</script>

<template>
  <div
    v-if="shown.place"
    class="prompt-spot"
    :class="{ 'prompt-spot--corner': shown.place.corner }"
    :style="controlStyle(shown.place, shown.paired ? 2 : 1)"
    @mousedown.prevent
  >
    <span v-if="shown.place.patch" class="prompt-spot__patch" :style="patchStyle(shown.place.patch)" aria-hidden="true"></span>
    <button
      class="prompt-spot__button"
      :class="{ 'prompt-spot__button--recording': shown.recording, 'prompt-spot__button--quiet': shown.arrow }"
      type="button"
      :disabled="!shown.recording && (frozen || listening)"
      :title="label"
      :aria-label="label"
      @touchstart="mic.touchstart"
      @touchend="mic.touchend"
      @touchcancel="mic.touchcancel"
      @click="mic.click"
    >
      <AppIcon :name="shown.recording ? 'stop' : 'mic'" />
    </button>
    <button
      v-if="shown.arrow"
      class="prompt-spot__button"
      type="button"
      :disabled="sending || frozen"
      :title="t('prompt.send')"
      :aria-label="t('prompt.send')"
      @touchstart="arrow.touchstart"
      @touchend="arrow.touchend"
      @touchcancel="arrow.touchcancel"
      @click="arrow.click"
    >
      <AppIcon name="send" />
    </button>
    <span v-else-if="shown.paired" class="prompt-spot__empty" aria-hidden="true" @touchstart.prevent @click.stop></span>
  </div>
</template>

<style lang="scss" scoped src="./PromptSpot.scss"></style>
