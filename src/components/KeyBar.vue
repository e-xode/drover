<script setup>
import { useI18n } from 'vue-i18n'

defineProps({
  ctrlArmed: { type: Boolean, default: false }
})
const emit = defineEmits(['key', 'ctrl'])
const { t } = useI18n()

const KEYS = [
  { id: 'esc', label: 'keys.esc', sequence: '\x1b' },
  { id: 'tab', label: 'keys.tab', sequence: '\t' },
  { id: 'up', text: '↑', sequence: '\x1b[A' },
  { id: 'down', text: '↓', sequence: '\x1b[B' },
  { id: 'left', text: '←', sequence: '\x1b[D' },
  { id: 'right', text: '→', sequence: '\x1b[C' },
  { id: 'enter', text: '↵', title: 'keys.enter', sequence: '\r' }
]
</script>

<template>
  <div class="key-bar scroll-edge">
    <button class="key-bar__key" :class="{ 'key-bar__key--armed': ctrlArmed }" type="button" :aria-pressed="ctrlArmed" @click="emit('ctrl')">
      {{ t('keys.ctrl') }}
    </button>
    <button v-for="key in KEYS" :key="key.id" class="key-bar__key" type="button" :aria-label="key.title && t(key.title)" @click="emit('key', key.sequence)">
      {{ key.text || t(key.label) }}
    </button>
  </div>
</template>

<style lang="scss" scoped src="./KeyBar.scss"></style>
