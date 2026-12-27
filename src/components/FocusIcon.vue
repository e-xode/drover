<script setup>
defineProps({
  leaving: { type: Boolean, default: false }
})
</script>

<template>
  <svg class="focus-icon" viewBox="0 0 16 16" aria-hidden="true">
    <path :d="leaving ? 'M6 2v4H2M10 2v4h4M6 14v-4H2M10 14v-4h4' : 'M2 6V2h4M10 2h4v4M2 10v4h4M14 10v4h-4'" />
  </svg>
</template>

<style lang="scss" scoped src="./FocusIcon.scss"></style>
