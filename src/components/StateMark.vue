<script setup>
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { INKS } from '../shared/icons'
import { arrivesDone, stateShape } from '../shared/states'
import AppIcon from './AppIcon.vue'

const REDUCED = '(prefers-reduced-motion: reduce)'

const props = defineProps({
  name: { type: String, required: true },
  labelKey: { type: String, default: '' }
})
const { t } = useI18n()
const label = computed(() => t(props.labelKey || `states.${props.name}`))
const arriving = ref(false)
let drawn = 0

function watched() {
  return document.visibilityState !== 'hidden' && !window.matchMedia(REDUCED).matches
}

function strokeEnded() {
  drawn += 1
  if (drawn >= INKS.done.length) {
    arriving.value = false
  }
}

watch(
  () => props.name,
  (name, before) => {
    drawn = 0
    arriving.value = arrivesDone(name, before) && watched()
  }
)
</script>

<template>
  <span class="state-mark" :class="[`state-mark--${name}`, { 'state-mark--arriving': arriving }]" role="img" :aria-label="label" :title="label" @animationend="strokeEnded"><AppIcon :name="stateShape(name)" /></span>
</template>

<style lang="scss" scoped src="./StateMark.scss"></style>
