<script setup>
import { computed, onBeforeUnmount, onMounted, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { createShortcutHold } from '../shared/shortcutHold'
import { pressesCombo } from '../shared/shortcuts'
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
  unplaced: { type: Boolean, default: false },
  frozen: { type: Boolean, default: false },
  answering: { type: Boolean, default: false },
  marked: { type: Boolean, default: false },
  keysOpen: { type: Boolean, default: false },
  awake: { type: Boolean, default: false },
  speaking: { type: Boolean, default: false },
  hushed: { type: Boolean, default: false },
  holds: { type: Boolean, default: false },
  desk: { type: Boolean, default: false },
  noticed: { type: Boolean, default: false },
  transcribing: { type: Boolean, default: false },
  shortcut: { type: Array, default: null }
})
const emit = defineEmits(['dictate', 'stop', 'send', 'keys', 'key', 'hold', 'sleep', 'abandon', 'hush'])
const { t } = useI18n()
const { shown, mic, arrow, holdable, key } = useBarPresses({
  live: () => ({
    place: props.dictates && (!props.answering || props.awake),
    answering: props.answering,
    hushed: props.hushed,
    recording: props.recording,
    paired: props.paired || props.sendable,
    arrow: props.sendable && !props.listening,
    unplaced: props.unplaced,
    awake: props.awake,
    speaking: props.speaking,
    holds: props.holds,
    transcribing: props.transcribing
  }),
  dictate: () => emit('dictate'),
  stop: () => emit('stop'),
  send: () => emit('send'),
  sleep: () => emit('sleep'),
  hold: () => emit('hold'),
  abandon: () => emit('abandon'),
  hush: () => emit('hush')
})
const label = computed(() => {
  if (shown.value.recording) {
    return t('prompt.stop')
  }
  if (shown.value.speaking) {
    return t('replies.stop')
  }
  if (shown.value.awake) {
    return t('listening.stop')
  }
  return t(shown.value.transcribing ? 'prompt.discard' : 'prompt.dictate')
})
const icon = computed(() => {
  if (shown.value.recording) {
    return 'stop'
  }
  if (shown.value.speaking) {
    return 'speaker'
  }
  return shown.value.transcribing && !shown.value.awake ? 'close' : 'mic'
})
const disabled = computed(() => !shown.value.recording && !shown.value.awake && !shown.value.transcribing && (props.frozen || props.listening))

const shortcutHold = createShortcutHold({
  matches: (event) => Boolean(props.shortcut) && pressesCombo(event, props.shortcut),
  blocked: () => Boolean(document.querySelector('[role="dialog"]')),
  disabled: () => disabled.value,
  holdable,
  press: key,
  hold: () => emit('hold')
})

watch(() => props.shortcut, shortcutHold.cancel)

onMounted(() => {
  window.addEventListener('keydown', shortcutHold.keydown, true)
  window.addEventListener('keyup', shortcutHold.keyup, true)
  window.addEventListener('blur', shortcutHold.blur)
})
onBeforeUnmount(() => {
  window.removeEventListener('keydown', shortcutHold.keydown, true)
  window.removeEventListener('keyup', shortcutHold.keyup, true)
  window.removeEventListener('blur', shortcutHold.blur)
  shortcutHold.stop()
})
</script>

<template>
  <div class="control-bar" :class="{ 'control-bar--desk': desk, 'control-bar--reach': !desk && !keysOpen && !noticed }" @mousedown.prevent>
    <span v-if="shown.place && shown.transcribing" class="control-bar__glide" aria-hidden="true"></span>
    <button
      v-if="!desk"
      class="control-bar__button control-bar__keys"
      :class="{ 'control-bar__keys--open': keysOpen }"
      type="button"
      :aria-expanded="keysOpen"
      :data-tip="t('prompt.keys')"
      :aria-label="t('prompt.keys')"
      @click="emit('keys')"
    >
      <AppIcon name="keyboard" bar />
      <span v-if="marked" class="control-bar__pip" role="status" :aria-label="t('states.waiting')"></span>
    </button>
    <AnswerKeys v-if="shown.answering" :class="{ 'answer-keys--beside': shown.place }" @key="(sequence) => emit('key', sequence)" />
    <div v-if="shown.place" class="control-bar__voice">
      <span v-if="shown.transcribing && !shown.answering" class="control-bar__word" role="status">{{ t('prompt.transcribing') }}</span>
      <button
        class="control-bar__button control-bar__mic"
        :class="{
          'control-bar__mic--recording': shown.recording,
          'control-bar__mic--quiet': shown.arrow,
          'control-bar__mic--awake': shown.awake && !shown.recording,
          'control-bar__mic--hushed': shown.awake && shown.hushed,
          'control-bar__mic--transcribing': shown.transcribing && !shown.awake
        }"
        type="button"
        :disabled="disabled"
        :data-tip="label"
        :aria-label="label"
        @touchstart="mic.touchstart"
        @touchmove="mic.touchmove"
        @touchend="mic.touchend"
        @touchcancel="mic.touchcancel"
        @mousedown="mic.mousedown"
        @click="mic.click"
      >
        <AppIcon :name="icon" bar />
      </button>
      <button
        v-if="shown.arrow && !shown.answering"
        class="control-bar__button control-bar__send"
        type="button"
        :disabled="sending || frozen || unplaced"
        :data-tip="t('prompt.send')"
        :aria-label="t('prompt.send')"
        @touchstart="arrow.touchstart"
        @touchmove="arrow.touchmove"
        @touchend="arrow.touchend"
        @touchcancel="arrow.touchcancel"
        @mousedown="arrow.mousedown"
        @click="arrow.click"
      >
        <AppIcon name="send" bar />
      </button>
      <span v-else-if="shown.paired && !shown.answering" class="control-bar__empty" aria-hidden="true" @touchstart.prevent @click.stop></span>
    </div>
  </div>
</template>

<style lang="scss" scoped src="./ControlBar.scss"></style>
