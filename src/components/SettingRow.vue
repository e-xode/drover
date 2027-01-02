<script setup>
defineProps({
  name: { type: String, required: true },
  stacked: { type: Boolean, default: false },
  beside: { type: Boolean, default: false },
  muted: { type: Boolean, default: false },
  dimmed: { type: Boolean, default: false }
})
</script>

<template>
  <div class="setting-row" :class="{ 'setting-row--stacked': stacked, 'setting-row--beside': beside, 'setting-row--muted': muted, 'setting-row--dimmed': dimmed }">
    <div class="setting-row__what">
      <span class="setting-row__name"><slot name="icon" />{{ name }}</span>
      <div v-if="beside && $slots.about" class="setting-row__about"><slot name="about" /></div>
    </div>
    <slot />
    <div v-if="!beside && $slots.about" class="setting-row__about setting-row__about--under"><slot name="about" /></div>
  </div>
</template>

<style lang="scss" scoped src="./SettingRow.scss"></style>
