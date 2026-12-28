<script setup>
import { FILLED, PARTS, PATHS } from '../shared/icons'

defineProps({
  name: { type: String, required: true, validator: (name) => name in PATHS || name in FILLED || name in PARTS },
  large: { type: Boolean, default: false }
})
</script>

<template>
  <svg class="app-icon" :class="[`app-icon--${name}`, { 'app-icon--large': large }]" viewBox="0 0 16 16" aria-hidden="true">
    <path v-if="PATHS[name]" :d="PATHS[name]" />
    <path v-if="FILLED[name]" class="app-icon__full" :d="FILLED[name]" />
    <path v-for="(part, index) in PARTS[name]" :key="index" class="app-icon__full" :class="`app-icon__part--${index + 1}`" :d="part" />
  </svg>
</template>

<style lang="scss" scoped src="./AppIcon.scss"></style>
