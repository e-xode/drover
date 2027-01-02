<script setup>
import AppIcon from './AppIcon.vue'

defineProps({
  name: { type: String, required: true },
  value: { type: String, default: '' },
  opens: { type: String, default: '' }
})
const emit = defineEmits(['open'])
</script>

<template>
  <button class="setting-link" type="button" :data-opens="opens || undefined" @click="emit('open')">
    <span class="setting-link__name">{{ name }}</span>
    <span class="setting-link__value">{{ value }}</span>
    <AppIcon class="setting-link__mark" name="chevron" />
    <span v-if="$slots.about" class="setting-link__about"><slot name="about" /></span>
  </button>
</template>

<style lang="scss" scoped src="./SettingLink.scss"></style>
