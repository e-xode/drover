<script setup>
import { computed, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { controlByte } from '../shared/bytes'
import { createTapGuard } from '../shared/tapGuard'

const props = defineProps({
  ctrlArmed: { type: Boolean, default: false }
})
const emit = defineEmits(['key', 'ctrl', 'keyboard'])
const { t } = useI18n()
const guard = createTapGuard()

const CTRL = { id: 'ctrl', label: 'keys.ctrl', act: () => emit('ctrl') }

function sending(id, sequence, shown) {
  return { id, ...shown, act: () => emit('key', sequence) }
}

const PLAIN = [
  sending('esc', '\x1b', { label: 'keys.esc' }),
  CTRL,
  sending('tab', '\t', { label: 'keys.tab' }),
  sending('shift-tab', '\x1b[Z', { text: '⇧Tab' }),
  sending('left', '\x1b[D', { text: '←' }),
  sending('right', '\x1b[C', { text: '→' }),
  sending('up', '\x1b[A', { text: '↑' }),
  sending('down', '\x1b[B', { text: '↓' }),
  sending('enter', '\r', { text: '↵', title: 'keys.enter' })
]

const CONTROLLED = [
  CTRL,
  ...['C', 'D', 'R', 'O', 'B', 'L', 'Z'].map((letter) => sending(`ctrl-${letter}`, controlByte(letter), { text: letter })),
  { id: 'keyboard', text: 'abc', title: 'keys.keyboard', act: () => emit('keyboard') }
]

const keys = computed(() => (props.ctrlArmed ? CONTROLLED : PLAIN))

watch(() => props.ctrlArmed, guard.swap, { flush: 'sync' })

function press(key) {
  if (guard.accepts()) {
    key.act()
  }
}
</script>

<template>
  <div class="key-bar">
    <button
      v-for="key in keys"
      :key="key.id"
      class="key-bar__key"
      :class="{ 'key-bar__key--armed': key.id === 'ctrl' && ctrlArmed }"
      type="button"
      :aria-label="key.title && t(key.title)"
      :aria-pressed="key.id === 'ctrl' ? ctrlArmed : undefined"
      @mousedown.prevent
      @click="press(key)"
    >
      {{ key.text || t(key.label) }}
    </button>
  </div>
</template>

<style lang="scss" scoped src="./KeyBar.scss"></style>
