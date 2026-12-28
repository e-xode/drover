<script setup>
import { FILLED, PATHS } from '../shared/icons'

defineProps({
  name: { type: String, required: true, validator: (name) => name in PATHS || name in FILLED }
})
</script>

<template>
  <svg class="app-icon" :class="`app-icon--${name}`" viewBox="0 0 16 16" aria-hidden="true">
    <path v-if="PATHS[name]" :d="PATHS[name]" />
    <path v-if="FILLED[name]" class="app-icon__full" :d="FILLED[name]" />
  </svg>
</template>

<style lang="scss" scoped src="./AppIcon.scss"></style>
