<script setup>
import AppIcon from './AppIcon.vue'

defineProps({
  title: { type: String, default: '' }
})
</script>

<template>
  <main class="gate">
    <div class="gate__card">
      <AppIcon class="gate__mark" name="mark" large />
      <h1 v-if="title" class="gate__title">{{ title }}</h1>
      <slot />
    </div>
    <slot name="below" />
  </main>
</template>

<style lang="scss" scoped src="./GateCard.scss"></style>
