<script setup>
import { computed } from 'vue'
import { neighbour } from '../shared/roving'

const props = defineProps({
  label: { type: String, required: true },
  options: { type: Array, required: true },
  chosen: { type: [String, Number], required: true }
})
const emit = defineEmits(['choose'])
const buttons = []
const values = computed(() => props.options.map((option) => option.value))
const entry = computed(() => (values.value.includes(props.chosen) ? props.chosen : values.value[0]))

function onKeydown(event, value) {
  const next = neighbour(values.value, value, event.key)
  if (next === null) {
    return
  }
  event.preventDefault()
  buttons[values.value.indexOf(next)]?.focus()
  emit('choose', next)
}
</script>

<template>
  <span class="choices" role="radiogroup" :aria-label="label">
    <button
      v-for="(option, index) in options"
      :key="option.value"
      :ref="(element) => (buttons[index] = element)"
      class="choice"
      type="button"
      role="radio"
      :aria-checked="option.value === chosen"
      :tabindex="option.value === entry ? 0 : -1"
      @click="emit('choose', option.value)"
      @keydown="onKeydown($event, option.value)"
    >
      {{ option.label }}
    </button>
  </span>
</template>

<style lang="scss" scoped src="./ChoiceGroup.scss"></style>
