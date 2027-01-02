<script setup>
defineProps({
  title: { type: String, default: '' }
})
</script>

<template>
  <section class="setting-group">
    <h3 v-if="title" class="setting-group__title">{{ title }}</h3>
    <slot />
  </section>
</template>

<style lang="scss" scoped src="./SettingGroup.scss"></style>
