<script setup>
import { computed, shallowRef, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { createPress } from '../shared/press'
import { controlPlace, controlStyle } from '../shared/promptControl'
import AppIcon from './AppIcon.vue'

const props = defineProps({
  spot: { type: Object, default: null },
  listening: { type: Boolean, default: false },
  recording: { type: Boolean, default: false },
  frozen: { type: Boolean, default: false }
})
const emit = defineEmits(['dictate', 'stop'])
const { t } = useI18n()
const held = shallowRef(null)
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
const place = computed(() => controlPlace({ held: held.value, spot: props.spot, last: last.value, recording: props.recording }))
const label = computed(() => t(props.recording ? 'prompt.stop' : 'prompt.dictate'))
const press = createPress({
  act: () => emit(props.recording ? 'stop' : 'dictate'),
  held: () => (held.value = place.value),
  released: () => (held.value = null)
})
</script>

<template>
  <button
    v-if="place"
    class="prompt-spot"
    :class="{ 'prompt-spot--recording': recording, 'prompt-spot--corner': place.corner }"
    :style="controlStyle(place)"
    type="button"
    :disabled="!recording && (frozen || listening)"
    :title="label"
    :aria-label="label"
    @mousedown.prevent
    @touchstart="press.touchstart"
    @touchend="press.touchend"
    @touchcancel="press.touchcancel"
    @click="press.click"
  >
    <span v-if="place.patch" class="prompt-spot__patch" :style="{ width: `${place.patch.width}px`, height: `${place.patch.height}px` }" aria-hidden="true"></span>
    <AppIcon :name="recording ? 'stop' : 'mic'" />
  </button>
</template>

<style lang="scss" scoped src="./PromptSpot.scss"></style>
