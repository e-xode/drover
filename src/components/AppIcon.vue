<script setup>
import { FILLED, INKS, LIT, PARTS, PATHS, SPOTS } from '../shared/icons'

defineProps({
  name: { type: String, required: true, validator: (name) => name in PATHS || name in FILLED || name in PARTS },
  large: { type: Boolean, default: false },
  bar: { type: Boolean, default: false }
})
</script>

<template>
  <svg class="app-icon" :class="[`app-icon--${name}`, { 'app-icon--large': large, 'app-icon--bar': bar }]" viewBox="0 0 16 16" aria-hidden="true">
    <path v-if="PATHS[name]" :d="PATHS[name]" />
    <path v-if="FILLED[name]" class="app-icon__full" :d="FILLED[name]" />
    <path v-for="(part, index) in PARTS[name]" :key="index" class="app-icon__full" :class="`app-icon__part--${index + 1}`" :d="part" />
    <path v-for="(part, index) in LIT[name]" :key="index" class="app-icon__full app-icon__lit" :class="`app-icon__lit--${index + 1}`" :d="part" />
    <path v-for="(ink, index) in INKS[name]" :key="index" class="app-icon__ink" :class="`app-icon__ink--${index + 1}`" pathLength="1" :d="ink" />
    <path v-if="SPOTS[name]" class="app-icon__spot" :class="{ 'app-icon__full': SPOTS[name] === FILLED[name] }" :d="SPOTS[name]" />
  </svg>
</template>

<style lang="scss" scoped src="./AppIcon.scss"></style>
