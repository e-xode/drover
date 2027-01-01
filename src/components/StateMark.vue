<script setup>
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useArrival } from '../shared/arrival'
import { INKS } from '../shared/icons'
import { stateShape } from '../shared/states'
import AppIcon from './AppIcon.vue'

const props = defineProps({
  name: { type: String, required: true },
  labelKey: { type: String, default: '' },
  finished: { type: Array, default: () => [] }
})
const { t } = useI18n()
const label = computed(() => t(props.labelKey || `states.${props.name}`))
const { arriving, strokeEnded } = useArrival(
  () => props.name,
  () => props.finished,
  INKS.done.length
)
</script>

<template>
  <span class="state-mark" :class="[`state-mark--${name}`, { 'state-mark--arriving': arriving }]" role="img" :aria-label="label" :data-tip="label" @animationend="strokeEnded"><AppIcon :name="stateShape(name)" /></span>
</template>

<style lang="scss" scoped src="./StateMark.scss"></style>
