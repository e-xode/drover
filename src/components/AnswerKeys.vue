<script setup>
import { useI18n } from 'vue-i18n'

const emit = defineEmits(['key'])
const { t } = useI18n()

const ANSWERS = [
  { id: 'one', text: '1', sequence: '1' },
  { id: 'two', text: '2', sequence: '2' },
  { id: 'three', text: '3', sequence: '3' },
  { id: 'up', text: '↑', sequence: '\x1b[A' },
  { id: 'down', text: '↓', sequence: '\x1b[B' },
  { id: 'enter', text: '↵', title: 'keys.enter', sequence: '\r' },
  { id: 'esc', label: 'keys.esc', sequence: '\x1b' }
]
</script>

<template>
  <div class="answer-keys">
    <button v-for="key in ANSWERS" :key="key.id" class="answer-keys__key" type="button" :aria-label="key.title && t(key.title)" @mousedown.prevent @click="emit('key', key.sequence)">
      <span class="answer-keys__face">{{ key.text || t(key.label) }}</span>
    </button>
  </div>
</template>

<style lang="scss" scoped src="./AnswerKeys.scss"></style>
