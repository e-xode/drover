<script setup>
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useBarPresses } from '../shared/useBarPresses'
import AnswerKeys from './AnswerKeys.vue'
import AppIcon from './AppIcon.vue'

const props = defineProps({
  dictates: { type: Boolean, default: false },
  listening: { type: Boolean, default: false },
  recording: { type: Boolean, default: false },
  paired: { type: Boolean, default: false },
  sendable: { type: Boolean, default: false },
  sending: { type: Boolean, default: false },
  frozen: { type: Boolean, default: false },
  answering: { type: Boolean, default: false },
  marked: { type: Boolean, default: false },
  keysOpen: { type: Boolean, default: false }
})
const emit = defineEmits(['dictate', 'stop', 'send', 'keys', 'key'])
const { t } = useI18n()
const { shown, mic, arrow } = useBarPresses({
  live: () => ({
    place: props.dictates && !props.answering,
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
  <div class="control-bar" @mousedown.prevent>
    <button
      class="control-bar__button control-bar__keys"
      :class="{ 'control-bar__keys--open': keysOpen }"
      type="button"
      :aria-expanded="keysOpen"
      :title="t('prompt.keys')"
      :aria-label="t('prompt.keys')"
      @click="emit('keys')"
    >
      <AppIcon name="keyboard" bar />
      <span v-if="marked" class="control-bar__pip" role="status" :aria-label="t('states.waiting')"></span>
    </button>
    <div v-if="shown.place" class="control-bar__voice">
      <button
        class="control-bar__button control-bar__mic"
        :class="{ 'control-bar__mic--recording': shown.recording, 'control-bar__mic--quiet': shown.arrow }"
        type="button"
        :disabled="!shown.recording && (frozen || listening)"
        :title="label"
        :aria-label="label"
        @touchstart="mic.touchstart"
        @touchend="mic.touchend"
        @touchcancel="mic.touchcancel"
        @click="mic.click"
      >
        <AppIcon :name="shown.recording ? 'stop' : 'mic'" bar />
      </button>
      <button
        v-if="shown.arrow"
        class="control-bar__button control-bar__send"
        type="button"
        :disabled="sending || frozen"
        :title="t('prompt.send')"
        :aria-label="t('prompt.send')"
        @touchstart="arrow.touchstart"
        @touchend="arrow.touchend"
        @touchcancel="arrow.touchcancel"
        @click="arrow.click"
      >
        <AppIcon name="send" bar />
      </button>
      <span v-else-if="shown.paired" class="control-bar__empty" aria-hidden="true" @touchstart.prevent @click.stop></span>
    </div>
    <AnswerKeys v-else-if="answering" @key="(sequence) => emit('key', sequence)" />
  </div>
</template>

<style lang="scss" scoped src="./ControlBar.scss"></style>
