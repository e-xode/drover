<script setup>
import { PATHS } from '../shared/icons'

defineProps({
  name: { type: String, required: true, validator: (name) => name in PATHS }
})
</script>

<template>
  <svg class="app-icon" :class="`app-icon--${name}`" viewBox="0 0 16 16" aria-hidden="true">
    <path :d="PATHS[name]" />
  </svg>
</template>

<style lang="scss" scoped src="./AppIcon.scss"></style>
