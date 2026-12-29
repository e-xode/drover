<script setup>
import { computed, shallowRef } from 'vue'
import { useI18n } from 'vue-i18n'
import { createPress } from '../shared/press'
import AppIcon from './AppIcon.vue'

const props = defineProps({
  spot: { type: Object, default: null },
  listening: { type: Boolean, default: false },
  frozen: { type: Boolean, default: false }
})
const emit = defineEmits(['dictate'])
const { t } = useI18n()
const held = shallowRef(null)
const place = computed(() => held.value || props.spot)
const press = createPress({
  act: () => emit('dictate'),
  held: () => (held.value = props.spot),
  released: () => (held.value = null)
})
</script>

<template>
  <button
    v-if="place"
    class="prompt-spot"
    :style="{ top: `${place.top}px`, right: `${place.right}px` }"
    type="button"
    :disabled="frozen || listening"
    :title="t('prompt.dictate')"
    :aria-label="t('prompt.dictate')"
    @mousedown.prevent
    @touchstart="press.touchstart"
    @touchend="press.touchend"
    @touchcancel="press.touchcancel"
    @click="press.click"
  >
    <span v-if="place.patch" class="prompt-spot__patch" :style="{ width: `${place.patch.width}px`, height: `${place.patch.height}px` }" aria-hidden="true"></span>
    <AppIcon name="mic" />
  </button>
</template>

<style lang="scss" scoped src="./PromptSpot.scss"></style>
