<script setup>
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { stateShape } from '../shared/states'
import AppIcon from './AppIcon.vue'

const props = defineProps({
  name: { type: String, required: true },
  labelKey: { type: String, default: '' }
})
const { t } = useI18n()
const label = computed(() => t(props.labelKey || `states.${props.name}`))
</script>

<template>
  <span class="state-mark" :class="`state-mark--${name}`" role="img" :aria-label="label" :title="label"><AppIcon :name="stateShape(name)" /></span>
</template>

<style lang="scss" scoped src="./StateMark.scss"></style>
